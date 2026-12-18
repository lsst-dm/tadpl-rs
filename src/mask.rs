//! In-memory bit masks, laid out as Python's `Mask` lays them out.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ndarray::{Array2, Array3, ArrayView2, s};

use crate::alloc::{element_count, filled};
use crate::archive::InputArchive;
use crate::archive::NdArray;
use crate::error::{Error, Result};
use crate::geom::Bbox;
use crate::model::{MaskModel, NumberType, Opaque};

/// Name and description of one mask plane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaskPlane {
    /// Plane name.
    pub name: String,
    /// Human-readable description.
    pub description: String,
}

/// Where one plane's bit lives in a mask array, as Python's `MaskPlaneBit` records it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaskPlaneBit {
    index: usize,
    mask: u64,
}

impl MaskPlaneBit {
    /// The bit of the plane at `overall_index` in a schema with `stride` bits per element.
    fn compute(overall_index: usize, stride: usize) -> MaskPlaneBit {
        MaskPlaneBit {
            index: overall_index / stride,
            mask: 1 << (overall_index % stride),
        }
    }

    /// Index into the last axis of the mask array.
    pub fn index(&self) -> usize {
        self.index
    }

    /// Value that selects just this plane's bit from an element of the mask array.
    pub fn mask(&self) -> u64 {
        self.mask
    }
}

/// The planes of a mask in bit order, where `None` marks an unused bit, and the integer type
/// of the mask array, as Python's `MaskSchema` holds them.
#[derive(Clone, Debug, PartialEq)]
pub struct MaskSchema {
    planes: Vec<Option<MaskPlane>>,
    dtype: NumberType,
    mask_size: usize,
    bits: BTreeMap<String, MaskPlaneBit>,
}

impl MaskSchema {
    /// Create a schema for mask arrays of `dtype`; an empty list becomes a single unused bit.
    ///
    /// Each element of the array holds [`MaskSchema::bits_per_element`] planes, so plane `n`,
    /// counting unused bits, is bit `n % bits` of element `n / bits`.
    /// When two planes share a name, the name refers to the later one, as in Python.
    /// Fails with [`Error::Invalid`] unless `dtype` is an integer type.
    pub fn new(planes: Vec<Option<MaskPlane>>, dtype: NumberType) -> Result<MaskSchema> {
        let planes = if planes.is_empty() {
            vec![None]
        } else {
            planes
        };
        let stride = MaskSchema::bits_per_element(dtype)?;
        let mask_size = planes.len().div_ceil(stride);
        let mut bits = BTreeMap::new();
        for (n, plane) in planes.iter().enumerate() {
            if let Some(plane) = plane {
                bits.insert(plane.name.clone(), MaskPlaneBit::compute(n, stride));
            }
        }
        Ok(MaskSchema {
            planes,
            dtype,
            mask_size,
            bits,
        })
    }

    /// Number of mask bits each element of a `dtype` array holds, as Python's
    /// `MaskSchema.bits_per_element` gives it: every bit of an unsigned type and all but the
    /// sign bit of a signed type.
    ///
    /// Fails with [`Error::Invalid`] and Python's message unless `dtype` is an integer type.
    pub fn bits_per_element(dtype: NumberType) -> Result<usize> {
        match dtype {
            NumberType::Uint8 => Ok(8),
            NumberType::Uint16 => Ok(16),
            NumberType::Uint32 => Ok(32),
            NumberType::Uint64 => Ok(64),
            NumberType::Int8 => Ok(7),
            NumberType::Int16 => Ok(15),
            NumberType::Int32 => Ok(31),
            NumberType::Int64 => Ok(63),
            NumberType::Bool | NumberType::Float32 | NumberType::Float64 => {
                Err(Error::Invalid(format!(
                    "dtype for masks must be an integer; got {dtype} with kind={}.",
                    dtype.kind()
                )))
            }
        }
    }

    /// The planes in bit order, including unused bits.
    pub fn planes(&self) -> &[Option<MaskPlane>] {
        &self.planes
    }

    /// Integer type of the mask arrays that use this schema.
    pub fn dtype(&self) -> NumberType {
        self.dtype
    }

    /// Number of elements in the last axis of a mask array that uses this schema.
    pub fn mask_size(&self) -> usize {
        self.mask_size
    }

    /// Element index and bit value of the named plane, or `None` for an unknown plane.
    pub fn bit(&self, name: &str) -> Option<MaskPlaneBit> {
        self.bits.get(name).copied()
    }

    /// Split the schema into schemas for `dtype` arrays of one element each, dropping unused
    /// bits, as Python's `MaskSchema.split` does.
    ///
    /// A schema with no planes splits into one schema with a single unused bit.
    pub fn split(&self, dtype: NumberType) -> Result<Vec<MaskSchema>> {
        let per_schema = MaskSchema::bits_per_element(dtype)?;
        let present: Vec<&MaskPlane> = self.planes.iter().flatten().collect();
        let mut schemas = present
            .chunks(per_schema)
            .map(|chunk| MaskSchema::new(chunk.iter().map(|&p| Some(p.clone())).collect(), dtype))
            .collect::<Result<Vec<_>>>()?;
        if schemas.is_empty() {
            schemas.push(MaskSchema::new(vec![None], dtype)?);
        }
        Ok(schemas)
    }
}

/// A mask array, indexed `(y, x, element)`, in the integer type of its schema.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub enum MaskArray {
    /// Unsigned 8-bit elements.
    U8(Array3<u8>),
    /// Unsigned 16-bit elements.
    U16(Array3<u16>),
    /// Unsigned 32-bit elements.
    U32(Array3<u32>),
    /// Unsigned 64-bit elements.
    U64(Array3<u64>),
    /// Signed 8-bit elements.
    I8(Array3<i8>),
    /// Signed 16-bit elements.
    I16(Array3<i16>),
    /// Signed 32-bit elements.
    I32(Array3<i32>),
    /// Signed 64-bit elements.
    I64(Array3<i64>),
}

/// Apply `$body` to the array inside any [`MaskArray`] variant, bound as `$array`.
macro_rules! with_mask_array {
    ($value:expr, $array:ident => $body:expr) => {
        match $value {
            MaskArray::U8($array) => $body,
            MaskArray::U16($array) => $body,
            MaskArray::U32($array) => $body,
            MaskArray::U64($array) => $body,
            MaskArray::I8($array) => $body,
            MaskArray::I16($array) => $body,
            MaskArray::I32($array) => $body,
            MaskArray::I64($array) => $body,
        }
    };
}

/// Map the array inside any [`MaskArray`] variant to an array of the same variant.
macro_rules! map_mask_array {
    ($value:expr, $array:ident => $body:expr) => {
        match $value {
            MaskArray::U8($array) => MaskArray::U8($body),
            MaskArray::U16($array) => MaskArray::U16($body),
            MaskArray::U32($array) => MaskArray::U32($body),
            MaskArray::U64($array) => MaskArray::U64($body),
            MaskArray::I8($array) => MaskArray::I8($body),
            MaskArray::I16($array) => MaskArray::I16($body),
            MaskArray::I32($array) => MaskArray::I32($body),
            MaskArray::I64($array) => MaskArray::I64($body),
        }
    };
}

impl MaskArray {
    /// A zero-filled array of `dtype` with `shape`.
    ///
    /// Fails with [`Error::Invalid`] if the array is too large to allocate.
    fn zeros(dtype: NumberType, shape: (usize, usize, usize)) -> Result<MaskArray> {
        fn zeros<T: Clone + Default>(shape: (usize, usize, usize)) -> Result<Array3<T>> {
            let len = element_count(&[shape.0, shape.1, shape.2])?;
            Array3::from_shape_vec(shape, filled(T::default(), len)?)
                .map_err(|e| Error::Invalid(format!("mask array of shape {shape:?}: {e}")))
        }
        Ok(match dtype {
            NumberType::Uint8 => MaskArray::U8(zeros(shape)?),
            NumberType::Uint16 => MaskArray::U16(zeros(shape)?),
            NumberType::Uint32 => MaskArray::U32(zeros(shape)?),
            NumberType::Uint64 => MaskArray::U64(zeros(shape)?),
            NumberType::Int8 => MaskArray::I8(zeros(shape)?),
            NumberType::Int16 => MaskArray::I16(zeros(shape)?),
            NumberType::Int32 => MaskArray::I32(zeros(shape)?),
            NumberType::Int64 => MaskArray::I64(zeros(shape)?),
            other => {
                return Err(Error::Invalid(format!(
                    "Mask array has a non-integer dtype: {other}."
                )));
            }
        })
    }

    /// The array's shape as `(ny, nx, mask_size)`.
    pub fn dim(&self) -> (usize, usize, usize) {
        with_mask_array!(self, a => a.dim())
    }

    /// Element type of the array.
    pub fn dtype(&self) -> NumberType {
        match self {
            MaskArray::U8(_) => NumberType::Uint8,
            MaskArray::U16(_) => NumberType::Uint16,
            MaskArray::U32(_) => NumberType::Uint32,
            MaskArray::U64(_) => NumberType::Uint64,
            MaskArray::I8(_) => NumberType::Int8,
            MaskArray::I16(_) => NumberType::Int16,
            MaskArray::I32(_) => NumberType::Int32,
            MaskArray::I64(_) => NumberType::Int64,
        }
    }

    /// Whether `bit` is set at each pixel.
    fn plane(&self, bit: MaskPlaneBit) -> Array2<bool> {
        with_mask_array!(self, a => a
            .slice(s![.., .., bit.index])
            .mapv(|v| v.bits() & bit.mask != 0))
    }

    /// OR the planes that `chunk_schema` shares with `schema` from `chunk` into this array,
    /// over the pixels the two arrays share, as Python's `Mask.update` does.
    ///
    /// `chunk` holds the single element of a mask whose schema is `chunk_schema`, and both
    /// arrays start at the same pixel.
    fn update(&mut self, schema: &MaskSchema, chunk: ArrayView2<i32>, chunk_schema: &MaskSchema) {
        let mut groups: BTreeMap<(usize, i64), u64> = BTreeMap::new();
        for (name, from) in &chunk_schema.bits {
            if let Some(to) = schema.bits.get(name) {
                let from_position = from.mask.trailing_zeros();
                let shift = i64::from(from_position) - i64::from(to.mask.trailing_zeros());
                *groups.entry((to.index, shift)).or_default() |= 1 << from_position;
            }
        }
        with_mask_array!(self, a => or_groups(a, chunk, &groups))
    }
}

/// Element types of a mask array.
trait MaskElement: Copy + std::ops::BitOrAssign {
    /// The element's bits, sign-extended for a signed type.
    fn bits(self) -> u64;
    /// The element whose bits are the low bits of `bits`.
    fn from_bits(bits: u64) -> Self;
}

macro_rules! mask_element {
    ($($t:ty),*) => {
        $(impl MaskElement for $t {
            fn bits(self) -> u64 {
                self as u64
            }
            fn from_bits(bits: u64) -> Self {
                bits as $t
            }
        })*
    };
}

mask_element!(u8, u16, u32, i8, i16, i32, i64);

impl MaskElement for u64 {
    fn bits(self) -> u64 {
        self
    }
    fn from_bits(bits: u64) -> Self {
        bits
    }
}

/// OR shifted bits of `chunk` into `out` for each `(element, shift) -> chunk bits` group.
fn or_groups<T: MaskElement>(
    out: &mut Array3<T>,
    chunk: ArrayView2<i32>,
    groups: &BTreeMap<(usize, i64), u64>,
) {
    let ny = out.dim().0.min(chunk.dim().0);
    let nx = out.dim().1.min(chunk.dim().1);
    let chunk = chunk.slice(s![..ny, ..nx]);
    for (&(index, shift), &chunk_bits) in groups {
        let mut lane = out.slice_mut(s![..ny, ..nx, index]);
        ndarray::Zip::from(&mut lane)
            .and(&chunk)
            .for_each(|out, &value| {
                let bits = u64::from(value as u32) & chunk_bits;
                let moved = if shift >= 0 {
                    bits >> shift
                } else {
                    bits << -shift
                };
                *out |= T::from_bits(moved);
            });
    }
}

/// A bit mask: one bit per plane in integer elements, laid out as its [`MaskSchema`] says.
#[derive(Clone, Debug)]
pub struct Mask {
    array: MaskArray,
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

    /// The mask array, indexed `(y, x, element)`.
    pub fn array(&self) -> &MaskArray {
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
            array: map_mask_array!(&self.array, a => a.slice(s![y, x, ..]).to_owned()),
            schema: self.schema.clone(),
            bbox: *bbox,
            metadata: self.metadata.clone(),
            butler_info: self.butler_info.clone(),
        })
    }

    /// Whether the named plane is set at each pixel, or `None` for an unknown plane.
    pub fn get(&self, name: &str) -> Option<Array2<bool>> {
        Some(self.array.plane(self.schema.bit(name)?))
    }

    /// Build a mask from its model, reading its arrays through [`InputArchive::get_array`],
    /// as Python's `MaskSerializationModel.deserialize` does.
    ///
    /// The box comes from the shape of the first array, and the declared `dtype`, which must
    /// be an integer type, sets the schema and the in-memory array type.
    /// Each stored array is a 2-d chunk of up to 31 planes in `int32`, as
    /// [`MaskSchema::split`] gives them; its values are cast to `int32` as numpy casts them,
    /// and its planes are ORed into the in-memory array over the pixels the two share.
    /// A single array holding the in-memory layout is not supported.
    /// The node's `metadata` and `butler_info` are kept, as Python's `_finish_deserialize` does.
    pub fn from_model(model: &MaskModel, archive: &dyn InputArchive) -> Result<Mask> {
        let first = model
            .data
            .first()
            .ok_or_else(|| Error::Invalid("mask has no arrays".into()))?;
        let [ny, nx] = match first.shape().as_slice() {
            &[ny, nx] | &[ny, nx, _] => [ny, nx],
            other => {
                return Err(Error::Invalid(format!(
                    "Invalid sequence for shape: {}.",
                    py_tuple(other)
                )));
            }
        };
        let bbox = Bbox::from_shape([ny, nx], model.yx0)?;
        if !model.dtype.is_integer() {
            return Err(Error::Invalid(format!(
                "Mask array has a non-integer dtype: {}.",
                model.dtype
            )));
        }
        let planes = model
            .planes
            .iter()
            .map(|p| {
                p.as_ref().map(|p| MaskPlane {
                    name: p.name.clone(),
                    description: p.description.clone(),
                })
            })
            .collect();
        let schema = MaskSchema::new(planes, model.dtype)?;
        if let [single] = model.data.as_slice()
            && single.shape() == [ny, nx, schema.mask_size()]
        {
            return Err(Error::Unsupported("native 3-D mask layout".into()));
        }
        let mut array = MaskArray::zeros(schema.dtype(), (ny, nx, schema.mask_size()))?;
        let chunk_schemas = schema.split(NumberType::Int32)?;
        if chunk_schemas.len() != model.data.len() {
            return Err(Error::Invalid(format!(
                "Number of mask arrays ({}) does not match expectation ({}).",
                model.data.len(),
                chunk_schemas.len()
            )));
        }
        for (data, chunk_schema) in model.data.iter().zip(&chunk_schemas) {
            let chunk = int32_chunk(archive.get_array(data.as_array_model())?)?;
            Bbox::from_shape([chunk.nrows(), chunk.ncols()], model.yx0)?;
            array.update(&schema, chunk.view(), chunk_schema);
        }
        Ok(Mask {
            array,
            schema,
            bbox,
            metadata: model.metadata.clone(),
            butler_info: model.butler_info.clone(),
        })
    }
}

/// A stored mask chunk as a 2-d `int32` array, cast as numpy's `np.array(a, dtype=np.int32)`
/// casts it.
///
/// Integers convert exactly and floats are truncated toward zero.
/// A float outside the `int32` range has no defined numpy result; this saturates it and sends
/// NaN to zero, which is what numpy gives on aarch64.
fn int32_chunk(array: NdArray) -> Result<Array2<i32>> {
    if array.shape().len() != 2 {
        return Err(Error::Invalid("Mask array must be 3-d.".into()));
    }
    let as_2d = |e: ndarray::ShapeError| Error::Invalid(format!("mask chunk: {e}"));
    Ok(match array {
        NdArray::U8(a) => a.mapv(i32::from).into_dimensionality().map_err(as_2d)?,
        NdArray::I16(a) => a.mapv(i32::from).into_dimensionality().map_err(as_2d)?,
        NdArray::I32(a) => a.into_dimensionality().map_err(as_2d)?,
        NdArray::F32(a) => a.mapv(|v| v as i32).into_dimensionality().map_err(as_2d)?,
        NdArray::F64(a) => a.mapv(|v| v as i32).into_dimensionality().map_err(as_2d)?,
    })
}

/// Format `items` as Python formats a tuple of integers.
fn py_tuple(items: &[usize]) -> String {
    let mut out = String::from("(");
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "{item}");
    }
    if items.len() == 1 {
        out.push(',');
    }
    out.push(')');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::InlineOnly;
    use crate::model::parse_tree;
    use ndarray::array;

    fn plane(name: &str) -> Option<MaskPlane> {
        Some(MaskPlane {
            name: name.into(),
            description: format!("{name} plane"),
        })
    }

    /// Planes `P0` to `P38` with an unused bit after `P4`.
    fn forty_planes() -> Vec<Option<MaskPlane>> {
        let mut planes: Vec<Option<MaskPlane>> = (0..5).map(|k| plane(&format!("P{k}"))).collect();
        planes.push(None);
        planes.extend((5..39).map(|k| plane(&format!("P{k}"))));
        planes
    }

    fn bit(index: usize, mask: u64) -> Option<MaskPlaneBit> {
        Some(MaskPlaneBit { index, mask })
    }

    /// A mask model with inline `int32` chunks.
    fn model(chunks: &[&str], planes: &[Option<MaskPlane>], dtype: &str) -> MaskModel {
        let data: Vec<String> = chunks
            .iter()
            .map(|c| format!(r#"{{"data": {c}, "datatype": "int32"}}"#))
            .collect();
        let planes: Vec<String> = planes
            .iter()
            .map(|p| match p {
                Some(p) => format!(r#"{{"name": "{}", "description": ""}}"#, p.name),
                None => "null".into(),
            })
            .collect();
        let text = format!(
            r#"{{"data": [{}], "yx0": [3, 4], "planes": [{}], "dtype": "{dtype}"}}"#,
            data.join(", "),
            planes.join(", ")
        );
        parse_tree(&text).unwrap()
    }

    fn invalid_message(model: &MaskModel) -> String {
        match Mask::from_model(model, &InlineOnly::new()) {
            Err(Error::Invalid(message)) => message,
            other => panic!("expected Error::Invalid, got {other:?}"),
        }
    }

    #[test]
    fn schema_layout_follows_the_dtype() {
        let schema = MaskSchema::new(forty_planes(), NumberType::Uint8).unwrap();
        assert_eq!(schema.planes().len(), 40);
        assert_eq!(schema.mask_size(), 5);
        assert_eq!(schema.bit("P4"), bit(0, 0x10));
        assert_eq!(schema.bit("P30"), bit(3, 0x80));
        assert_eq!(schema.bit("P38"), bit(4, 0x80));
        let schema = MaskSchema::new(forty_planes(), NumberType::Int32).unwrap();
        assert_eq!(schema.mask_size(), 2);
        assert_eq!(schema.bit("P29"), bit(0, 1 << 30));
        assert_eq!(schema.bit("P30"), bit(1, 1));
        let schema = MaskSchema::new(forty_planes(), NumberType::Uint64).unwrap();
        assert_eq!(schema.mask_size(), 1);
        assert_eq!(schema.bit("P38"), bit(0, 1 << 39));
        assert_eq!(schema.bit("nope"), None);
        assert_eq!(schema.dtype(), NumberType::Uint64);
    }

    #[test]
    fn bits_per_element_matches_python() {
        for (dtype, bits) in [
            (NumberType::Uint8, 8),
            (NumberType::Uint16, 16),
            (NumberType::Uint32, 32),
            (NumberType::Uint64, 64),
            (NumberType::Int8, 7),
            (NumberType::Int16, 15),
            (NumberType::Int32, 31),
            (NumberType::Int64, 63),
        ] {
            assert_eq!(MaskSchema::bits_per_element(dtype).unwrap(), bits);
        }
        for (dtype, kind) in [
            (NumberType::Bool, 'b'),
            (NumberType::Float32, 'f'),
            (NumberType::Float64, 'f'),
        ] {
            match MaskSchema::new(vec![], dtype) {
                Err(Error::Invalid(message)) => assert_eq!(
                    message,
                    format!("dtype for masks must be an integer; got {dtype} with kind={kind}.")
                ),
                other => panic!("{dtype}: {other:?}"),
            }
        }
    }

    #[test]
    fn a_repeated_name_refers_to_the_later_plane() {
        let planes = vec![plane("A"), plane("B"), plane("A")];
        let schema = MaskSchema::new(planes, NumberType::Uint8).unwrap();
        assert_eq!(schema.bit("A"), bit(0, 4));
        let mask = Mask::from_model(
            &model(&["[[5]]"], &[plane("A"), plane("B"), plane("A")], "uint8"),
            &InlineOnly::new(),
        )
        .unwrap();
        assert_eq!(mask.array(), &MaskArray::U8(array![[[4]]]));
    }

    #[test]
    fn split_groups_planes_per_element() {
        let schema = MaskSchema::new(forty_planes(), NumberType::Uint8).unwrap();
        let split = schema.split(NumberType::Int32).unwrap();
        assert_eq!(split.len(), 2);
        assert_eq!(split[0].planes().len(), 31);
        assert_eq!(split[1].planes().len(), 8);
        assert_eq!(split[1].bit("P31"), bit(0, 1));
        assert_eq!(split[1].bit("P32"), bit(0, 1 << 1));
        let empty = MaskSchema::new(vec![None, None], NumberType::Uint8).unwrap();
        let split = empty.split(NumberType::Int32).unwrap();
        assert_eq!(split.len(), 1);
        assert_eq!(split[0].planes(), &[None]);
        assert_eq!(
            MaskSchema::new(vec![], NumberType::Uint8)
                .unwrap()
                .mask_size(),
            1
        );
    }

    #[test]
    fn chunks_unpack_into_the_declared_dtype() {
        let chunks = ["[[1073741824, 0], [0, 1]]", "[[128, 0], [0, 0]]"];
        let uint8 = Mask::from_model(
            &model(&chunks, &forty_planes(), "uint8"),
            &InlineOnly::new(),
        )
        .unwrap();
        let MaskArray::U8(a) = uint8.array() else {
            panic!("expected uint8");
        };
        assert_eq!(a.dim(), (2, 2, 5));
        assert_eq!(a[[0, 0, 3]], 0x80, "P30");
        assert_eq!(a[[0, 0, 4]], 0x80, "P38");
        assert_eq!(a[[1, 1, 0]], 1, "P0");
        assert_eq!(
            uint8.get("P30").unwrap(),
            array![[true, false], [false, false]]
        );
        assert_eq!(
            uint8.get("P38").unwrap(),
            array![[true, false], [false, false]]
        );
        assert_eq!(
            uint8.get("P0").unwrap(),
            array![[false, false], [false, true]]
        );
        assert!(uint8.get("nope").is_none());
        assert_eq!(uint8.bbox(), &Bbox::from_shape([2, 2], [3, 4]).unwrap());

        let int32 = Mask::from_model(
            &model(&chunks, &forty_planes(), "int32"),
            &InlineOnly::new(),
        )
        .unwrap();
        let MaskArray::I32(a) = int32.array() else {
            panic!("expected int32");
        };
        assert_eq!(a.dim(), (2, 2, 2));
        assert_eq!(a[[0, 0, 1]], 1 | (1 << 8), "P30 and P38");
        assert_eq!(int32.get("P30"), uint8.get("P30"));
        assert_eq!(int32.get("P38"), uint8.get("P38"));
    }

    #[test]
    fn non_integer_dtypes_are_refused() {
        for dtype in ["float32", "float64", "bool"] {
            assert_eq!(
                invalid_message(&model(&["[[0]]"], &[plane("A")], dtype)),
                format!("Mask array has a non-integer dtype: {dtype}.")
            );
        }
    }

    #[test]
    fn wrong_chunk_count_is_invalid() {
        assert_eq!(
            invalid_message(&model(&["[[0]]"], &forty_planes(), "uint8")),
            "Number of mask arrays (1) does not match expectation (2)."
        );
        assert_eq!(
            invalid_message(&model(&["[[0]]", "[[0]]"], &[None], "uint8")),
            "Number of mask arrays (2) does not match expectation (1)."
        );
    }

    #[test]
    fn chunks_of_other_shapes_fill_the_overlap() {
        let chunks = ["[[1, 1], [1, 1]]", "[[1], [1], [1]]"];
        let mask = Mask::from_model(
            &model(&chunks, &forty_planes(), "uint8"),
            &InlineOnly::new(),
        )
        .unwrap();
        assert_eq!(mask.get("P0").unwrap(), array![[true, true], [true, true]]);
        assert_eq!(
            mask.get("P31").unwrap(),
            array![[true, false], [true, false]]
        );
    }

    #[test]
    fn huge_masks_are_errors() {
        for (shape, planes) in [
            ([3_000_000_000_usize, 3_000_000_000], 1),
            ([1 << 31, 1 << 31], 4097),
            ([1 << 20, 1 << 20], 4097),
        ] {
            let mut model = model(&["[[0]]"], &[plane("A")], "uint8");
            model.planes = vec![None; planes - 1];
            model.planes.push(Some(crate::model::MaskPlaneModel {
                name: "A".into(),
                description: String::new(),
            }));
            model.data = vec![crate::model::PlainArray::Reference(
                crate::model::ArrayReference {
                    source: crate::model::ArraySource::Name("fits:MASK".into()),
                    shape: shape.to_vec(),
                    datatype: NumberType::Int32,
                    byteorder: None,
                },
            )];
            assert!(
                matches!(
                    Mask::from_model(&model, &InlineOnly::new()),
                    Err(Error::Invalid(_))
                ),
                "{shape:?} with {planes} planes"
            );
        }
    }

    #[test]
    fn malformed_chunks_are_invalid() {
        assert!(
            invalid_message(&model(&["[[1], [1]]", "[[]]"], &forty_planes(), "uint8"))
                .starts_with("Interval must have positive size")
        );
        assert_eq!(
            invalid_message(&model(&["[[1], [1]]", "[[[1]]]"], &forty_planes(), "uint8")),
            "Mask array must be 3-d."
        );
        assert_eq!(
            invalid_message(&model(&["[1, 1]"], &[plane("A")], "uint8")),
            "Invalid sequence for shape: (2,)."
        );
        assert!(
            invalid_message(&model(&["[[]]"], &[plane("A")], "uint8"))
                .starts_with("Interval must have positive size")
        );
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
        let reference: Reference = parse_tree(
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
        assert_eq!(sub.array().dtype(), mask.array().dtype());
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
        let native = r#"{"data": [[[0, 0], [0, 0]], [[0, 0], [0, 0]]], "datatype": "uint8"}"#;
        let inline: InlineArray = parse_tree(native).unwrap();
        model.mask.data = vec![PlainArray::Inline(inline)];
        assert!(matches!(
            Mask::from_model(&model.mask, &archive),
            Err(Error::Unsupported(_))
        ));
        let other = r#"{"data": [[[0], [0]], [[0], [0]]], "datatype": "uint8"}"#;
        model.mask.data = vec![PlainArray::Inline(parse_tree(other).unwrap())];
        match Mask::from_model(&model.mask, &archive) {
            Err(Error::Invalid(message)) => assert_eq!(message, "Mask array must be 3-d."),
            other => panic!("{other:?}"),
        }
    }
}
