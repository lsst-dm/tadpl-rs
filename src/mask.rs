//! In-memory bit masks.

use ndarray::{Array2, Array3, s};

use crate::archive::InputArchive;
use crate::archive::NdArray;
use crate::error::{Error, Result};
use crate::geom::Bbox;
use crate::model::{MaskModel, Opaque, PlainArray};

/// Number of planes stored in each on-disk integer array.
const PLANES_PER_CHUNK: usize = 31;

/// Name and description of one mask plane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaskPlane {
    /// Plane name.
    pub name: String,
    /// Human-readable description.
    pub description: String,
}

/// The planes of a mask in bit order, where `None` marks an unused bit.
#[derive(Clone, Debug)]
pub struct MaskSchema {
    planes: Vec<Option<MaskPlane>>,
}

impl MaskSchema {
    /// Create a schema; an empty list becomes a single unused bit.
    pub fn new(planes: Vec<Option<MaskPlane>>) -> MaskSchema {
        let planes = if planes.is_empty() {
            vec![None]
        } else {
            planes
        };
        MaskSchema { planes }
    }

    /// The planes in bit order, including unused bits.
    pub fn planes(&self) -> &[Option<MaskPlane>] {
        &self.planes
    }

    /// Number of bytes per pixel in the in-memory array.
    pub fn mask_size(&self) -> usize {
        self.planes.len().div_ceil(8)
    }

    /// Byte index and bit value of the named plane in the in-memory array.
    pub fn bit(&self, name: &str) -> Option<(usize, u8)> {
        let n = self
            .planes
            .iter()
            .position(|p| p.as_ref().is_some_and(|p| p.name == name))?;
        Some((n / 8, 1 << (n % 8)))
    }
}

/// A bit mask: `u8` bytes per pixel holding one bit per plane.
#[derive(Clone, Debug)]
pub struct Mask {
    array: Array3<u8>,
    schema: MaskSchema,
    bbox: Bbox,
    metadata: Option<Opaque>,
    butler_info: Option<Opaque>,
}

impl Mask {
    /// The planes in bit order, including unused bits.
    pub fn planes(&self) -> &[Option<MaskPlane>] {
        self.schema.planes()
    }

    /// The plane schema.
    pub fn schema(&self) -> &MaskSchema {
        &self.schema
    }

    /// The packed bits, indexed `(y, x, byte)`.
    pub fn array(&self) -> &Array3<u8> {
        &self.array
    }

    /// Pixel region the mask covers.
    pub fn bbox(&self) -> &Bbox {
        &self.bbox
    }

    /// The unstructured metadata of the mask's node, when the file records any.
    pub fn metadata(&self) -> Option<&Opaque> {
        self.metadata.as_ref()
    }

    /// The butler dataset information of the mask's node, when the file records any.
    pub fn butler_info(&self) -> Option<&Opaque> {
        self.butler_info.as_ref()
    }

    /// The part of the mask inside `bbox`, given in the same pixel coordinates as [`Mask::bbox`].
    ///
    /// The result owns a copy of the pixels, has `bbox` as its bounding box and keeps the schema,
    /// the metadata and the butler information, as Python's `Mask.__getitem__` does.
    /// Fails with [`Error::OutOfBounds`] unless the mask's box contains `bbox`.
    pub fn subset(&self, bbox: &Bbox) -> Result<Mask> {
        let [y, x] = bbox.slice_within(&self.bbox)?;
        Ok(Mask {
            array: self.array.slice(s![y, x, ..]).to_owned(),
            schema: self.schema.clone(),
            bbox: *bbox,
            metadata: self.metadata.clone(),
            butler_info: self.butler_info.clone(),
        })
    }

    /// Whether the named plane is set at each pixel, or `None` for an unknown plane.
    pub fn get(&self, name: &str) -> Option<Array2<bool>> {
        let (byte, bit) = self.schema.bit(name)?;
        Some(self.array.slice(s![.., .., byte]).mapv(|v| v & bit != 0))
    }

    /// Build a mask from its model, reading referenced arrays from `archive`.
    ///
    /// The node's `metadata` and `butler_info` are kept, as Python's `_finish_deserialize` does.
    pub fn from_model(model: &MaskModel, archive: &dyn InputArchive) -> Result<Mask> {
        let arrays = model
            .data
            .iter()
            .map(|a| match a {
                PlainArray::Inline(inline) => crate::archive::decode_inline(inline),
                PlainArray::Reference(_) => archive.get_array(a),
            })
            .collect::<Result<Vec<_>>>()?;
        if let [single] = arrays.as_slice()
            && single.shape().len() == 3
        {
            return Err(Error::Unsupported("native 3-D mask layout".into()));
        }
        let chunks = arrays
            .into_iter()
            .map(|a| match a {
                NdArray::I32(a) => a
                    .into_dimensionality::<ndarray::Ix2>()
                    .map_err(|e| Error::Invalid(format!("mask array is not two-dimensional: {e}"))),
                _ => Err(Error::Invalid("mask arrays must be int32".into())),
            })
            .collect::<Result<Vec<_>>>()?;
        let schema = MaskSchema::new(
            model
                .planes
                .iter()
                .map(|p| {
                    p.as_ref().map(|p| MaskPlane {
                        name: p.name.clone(),
                        description: p.description.clone(),
                    })
                })
                .collect(),
        );
        let array = unpack_chunks(&chunks, &schema)?;
        let (ny, nx, _) = array.dim();
        let bbox = Bbox::from_shape([ny, nx], model.yx0)?;
        Ok(Mask {
            array,
            schema,
            bbox,
            metadata: model.metadata.clone(),
            butler_info: model.butler_info.clone(),
        })
    }
}

/// Pack the on-disk integer arrays into the in-memory byte layout.
///
/// Non-null plane `m` is bit `m % 31` of chunk `m / 31`; it lands at plane index `n`
/// of `schema`, which counts the unused bits too.
pub(crate) fn unpack_chunks(chunks: &[Array2<i32>], schema: &MaskSchema) -> Result<Array3<u8>> {
    let non_null = schema.planes().iter().flatten().count();
    let expected = non_null.div_ceil(PLANES_PER_CHUNK).max(1);
    if chunks.len() != expected {
        return Err(Error::Invalid(format!(
            "mask has {} arrays but {non_null} planes need {expected}",
            chunks.len()
        )));
    }
    let dim = chunks[0].dim();
    if let Some(bad) = chunks.iter().find(|c| c.dim() != dim) {
        return Err(Error::Invalid(format!(
            "mask arrays have shapes {dim:?} and {:?}",
            bad.dim()
        )));
    }
    let mut packed = Array3::<u8>::zeros((dim.0, dim.1, schema.mask_size()));
    let present = schema
        .planes()
        .iter()
        .enumerate()
        .filter_map(|(n, p)| p.as_ref().map(|_| n));
    for (m, n) in present.enumerate() {
        let chunk = &chunks[m / PLANES_PER_CHUNK];
        let shift = m % PLANES_PER_CHUNK;
        let bit = 1u8 << (n % 8);
        let mut bytes = packed.slice_mut(s![.., .., n / 8]);
        for (out, &v) in bytes.iter_mut().zip(chunk.iter()) {
            if (v >> shift) & 1 != 0 {
                *out |= bit;
            }
        }
    }
    Ok(packed)
}
#[cfg(test)]
mod tests {
    use super::*;
    use ndarray::{Array2, array};

    fn plane(name: &str) -> Option<MaskPlane> {
        Some(MaskPlane {
            name: name.into(),
            description: format!("{name} plane"),
        })
    }

    fn forty_plane_schema() -> MaskSchema {
        let mut planes: Vec<Option<MaskPlane>> = (0..5).map(|k| plane(&format!("P{k}"))).collect();
        planes.push(None);
        planes.extend((5..39).map(|k| plane(&format!("P{k}"))));
        MaskSchema::new(planes)
    }

    #[test]
    fn unpack_forty_planes_with_placeholder() {
        let schema = forty_plane_schema();
        assert_eq!(schema.planes().len(), 40);
        assert_eq!(schema.mask_size(), 5);
        assert_eq!(schema.bit("P30"), Some((3, 0x80)));
        assert_eq!(schema.bit("P38"), Some((4, 0x80)));
        let chunks = [array![[1 << 30]], array![[1 << 7]]];
        let packed = unpack_chunks(&chunks, &schema).unwrap();
        assert_eq!(packed.shape(), [1, 1, 5]);
        for byte in 0..5 {
            let want = if byte == 3 || byte == 4 { 0x80 } else { 0 };
            assert_eq!(packed[[0, 0, byte]], want, "byte {byte}");
        }
        let mask = Mask {
            array: packed,
            schema,
            bbox: Bbox::from_shape([1, 1], [0, 0]).unwrap(),
            metadata: None,
            butler_info: None,
        };
        assert_eq!(mask.get("P30").unwrap(), array![[true]]);
        assert_eq!(mask.get("P38").unwrap(), array![[true]]);
        assert_eq!(mask.get("P5").unwrap(), array![[false]]);
        assert!(mask.get("nope").is_none());
    }

    #[test]
    fn wrong_chunk_count_is_invalid() {
        let chunks = [Array2::<i32>::zeros((1, 1))];
        assert!(matches!(
            unpack_chunks(&chunks, &forty_plane_schema()),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            unpack_chunks(&[], &MaskSchema::new(vec![])),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn mismatched_chunk_shapes_are_invalid() {
        let chunks = [Array2::<i32>::zeros((1, 1)), Array2::<i32>::zeros((1, 2))];
        assert!(matches!(
            unpack_chunks(&chunks, &forty_plane_schema()),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn empty_plane_list_has_one_byte() {
        assert_eq!(MaskSchema::new(vec![]).mask_size(), 1);
    }
}

#[cfg(all(test, feature = "json"))]
mod json_tests {
    use std::collections::BTreeMap;

    use serde::Deserialize;

    use super::*;
    use crate::archive::json::JsonArchive;
    use crate::image::{Image, ImageArray};
    use crate::model::{InlineArray, MaskedImageModel, PlainArray, parse_tree};

    const FIXTURE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/json/visit_image/visit_image-1.1.0-dp2.json"
    );

    #[derive(Deserialize)]
    struct RefArray {
        unit: String,
        values: Vec<Vec<f64>>,
    }

    #[derive(Deserialize)]
    struct RefPlaneInfo {
        name: String,
    }

    #[derive(Deserialize)]
    struct RefMask {
        planes: Vec<RefPlaneInfo>,
        bits: BTreeMap<String, Vec<Vec<u8>>>,
    }

    #[derive(Deserialize)]
    struct Reference {
        image: RefArray,
        variance: RefArray,
        mask: RefMask,
    }

    #[test]
    fn inline_fixture_matches_reference() {
        let bytes = std::fs::read(FIXTURE).unwrap();
        let reference: Reference = json5::from_str(
            &std::fs::read_to_string(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/data/reference/visit_image-1.1.0-dp2.json"
            ))
            .unwrap(),
        )
        .unwrap();
        let archive = JsonArchive::open(&bytes).unwrap();
        let model: MaskedImageModel = archive.tree().unwrap().parse().unwrap();
        let mask = Mask::from_model(&model.mask, &archive).unwrap();
        assert_eq!(mask.bbox().shape(), [16, 16]);
        assert!(!reference.mask.planes.is_empty());
        for p in &reference.mask.planes {
            let want = &reference.mask.bits[&p.name];
            let got = mask.get(&p.name).unwrap();
            for ((y, x), &v) in got.indexed_iter() {
                assert_eq!(u8::from(v), want[y][x], "{} [{y}][{x}]", p.name);
            }
        }
        for (got, want) in [
            (&model.image, &reference.image),
            (&model.variance, &reference.variance),
        ] {
            let image = Image::from_model(got, &archive).unwrap();
            assert_eq!(image.unit(), Some(want.unit.as_str()));
            let ImageArray::F32(a) = image.array() else {
                panic!("expected F32");
            };
            for ((y, x), &v) in a.indexed_iter() {
                let w = want.values[y][x] as f32;
                assert!(v.to_bits() == w.to_bits() || (v.is_nan() && w.is_nan()));
            }
        }
    }

    #[test]
    fn subset_matches_slice_of_every_plane() {
        use crate::geom::Interval;

        let bytes = std::fs::read(FIXTURE).unwrap();
        let archive = JsonArchive::open(&bytes).unwrap();
        let model: MaskedImageModel = archive.tree().unwrap().parse().unwrap();
        let mask = Mask::from_model(&model.mask, &archive).unwrap();
        let [y0, x0] = mask.bbox().start();
        let bbox = Bbox::new(
            Interval::new(y0 + 2, y0 + 9).unwrap(),
            Interval::new(x0 + 3, x0 + 12).unwrap(),
        );
        let sub = mask.subset(&bbox).unwrap();
        assert_eq!(sub.bbox(), &bbox);
        assert_eq!(sub.planes(), mask.planes());
        assert_eq!(sub.array().dim().2, mask.array().dim().2);
        let mut names = 0;
        for plane in mask.planes().iter().flatten() {
            let full = mask.get(&plane.name).unwrap();
            let part = sub.get(&plane.name).unwrap();
            assert_eq!(part, full.slice(s![2..9, 3..12]));
            names += 1;
        }
        assert!(names > 0);
        let outside = Bbox::from_shape([100, 100], [y0, x0]).unwrap();
        assert!(matches!(mask.subset(&outside), Err(Error::OutOfBounds(_))));
    }

    #[test]
    fn three_d_mask_is_unsupported() {
        let bytes = std::fs::read(FIXTURE).unwrap();
        let archive = JsonArchive::open(&bytes).unwrap();
        let mut model: MaskedImageModel = archive.tree().unwrap().parse().unwrap();
        let inline: InlineArray =
            parse_tree(r#"{"data": [[[0], [0]], [[0], [0]]], "datatype": "uint8"}"#).unwrap();
        model.mask.data = vec![PlainArray::Inline(inline)];
        assert!(matches!(
            Mask::from_model(&model.mask, &archive),
            Err(Error::Unsupported(_))
        ));
    }
}
