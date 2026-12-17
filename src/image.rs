//! In-memory images.

use ndarray::{Array2, Ix2};

use crate::archive::{InputArchive, NdArray, decode_inline};
use crate::error::{Error, Result};
use crate::geom::Bbox;
use crate::model::{ArrayData, ImageModel, PlainArray};

/// Two-dimensional pixel values of any supported element type.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub enum ImageArray {
    /// Unsigned 8-bit integers.
    U8(Array2<u8>),
    /// Signed 16-bit integers.
    I16(Array2<i16>),
    /// Signed 32-bit integers.
    I32(Array2<i32>),
    /// 32-bit floats.
    F32(Array2<f32>),
    /// 64-bit floats.
    F64(Array2<f64>),
}

impl ImageArray {
    /// The array's shape as `(ny, nx)`.
    pub fn shape(&self) -> [usize; 2] {
        let s = match self {
            ImageArray::U8(a) => a.dim(),
            ImageArray::I16(a) => a.dim(),
            ImageArray::I32(a) => a.dim(),
            ImageArray::F32(a) => a.dim(),
            ImageArray::F64(a) => a.dim(),
        };
        [s.0, s.1]
    }
}

impl TryFrom<NdArray> for ImageArray {
    type Error = Error;

    fn try_from(array: NdArray) -> Result<Self> {
        let rank_error = |shape: &[usize]| {
            Error::Invalid(format!(
                "image array has shape {shape:?}, not two dimensions"
            ))
        };
        let shape = array.shape().to_vec();
        macro_rules! two_d {
            ($variant:ident, $a:expr) => {
                ImageArray::$variant(
                    $a.into_dimensionality::<Ix2>()
                        .map_err(|_| rank_error(&shape))?,
                )
            };
        }
        Ok(match array {
            NdArray::U8(a) => two_d!(U8, a),
            NdArray::I16(a) => two_d!(I16, a),
            NdArray::I32(a) => two_d!(I32, a),
            NdArray::F32(a) => two_d!(F32, a),
            NdArray::F64(a) => two_d!(F64, a),
        })
    }
}

/// An image with its unit and its place in the parent pixel grid.
#[derive(Clone, Debug)]
pub struct Image {
    /// Pixel values.
    pub array: ImageArray,
    /// Unit of the values, when the file records one.
    pub unit: Option<String>,
    /// Pixel region the array covers.
    pub bbox: Bbox,
}

/// Bounding box of an array of `shape` whose first pixel is at `yx0`.
///
/// The box must not overflow the pixel coordinates.
pub(crate) fn checked_bbox(shape: [usize; 2], yx0: [i64; 2]) -> Result<Bbox> {
    for (n, start) in shape.into_iter().zip(yx0) {
        i64::try_from(n)
            .ok()
            .and_then(|n| start.checked_add(n))
            .ok_or_else(|| Error::Invalid("array extent overflows the pixel grid".into()))?;
    }
    Ok(Bbox::from_shape(shape, yx0))
}

impl ImageArray {
    /// A copy of the rows and columns in the given index ranges.
    fn slice(&self, [y, x]: [std::ops::Range<usize>; 2]) -> ImageArray {
        let window = ndarray::s![y, x];
        match self {
            ImageArray::U8(a) => ImageArray::U8(a.slice(window).to_owned()),
            ImageArray::I16(a) => ImageArray::I16(a.slice(window).to_owned()),
            ImageArray::I32(a) => ImageArray::I32(a.slice(window).to_owned()),
            ImageArray::F32(a) => ImageArray::F32(a.slice(window).to_owned()),
            ImageArray::F64(a) => ImageArray::F64(a.slice(window).to_owned()),
        }
    }
}

impl Image {
    /// The part of the image inside `bbox`, given in the same pixel coordinates as [`Image::bbox`].
    ///
    /// The result owns a copy of the pixels and has `bbox` as its bounding box.
    /// Fails with [`Error::OutOfBounds`] unless the image's box contains `bbox`.
    pub fn subset(&self, bbox: &Bbox) -> Result<Image> {
        let ranges = bbox.slice_within(&self.bbox)?;
        Ok(Image {
            array: self.array.slice(ranges),
            unit: self.unit.clone(),
            bbox: *bbox,
        })
    }

    /// Build an image from its model, reading referenced arrays from `archive`.
    pub fn from_model(model: &ImageModel, archive: &dyn InputArchive) -> Result<Image> {
        let (nd, unit) = match &model.data {
            ArrayData::ReferenceQuantity { value, unit } => (
                archive.get_array(&PlainArray::Reference(value.clone()))?,
                Some(unit.clone()),
            ),
            ArrayData::InlineQuantity { value, unit } => {
                (decode_inline(value)?, Some(unit.clone()))
            }
            ArrayData::Reference(value) => (
                archive.get_array(&PlainArray::Reference(value.clone()))?,
                None,
            ),
            ArrayData::Inline(value) => (decode_inline(value)?, None),
        };
        let array = ImageArray::try_from(nd)?;
        let bbox = checked_bbox(array.shape(), model.yx0)?;
        Ok(Image { array, unit, bbox })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ndarray::ArrayD;

    #[test]
    fn rank_other_than_two_is_invalid() {
        let a = NdArray::U8(ArrayD::zeros(vec![2, 2, 1]));
        assert!(matches!(ImageArray::try_from(a), Err(Error::Invalid(_))));
        let a = NdArray::F32(ArrayD::zeros(vec![3, 2]));
        assert_eq!(ImageArray::try_from(a).unwrap().shape(), [3, 2]);
    }

    #[test]
    fn extent_overflow_is_invalid() {
        assert!(matches!(
            checked_bbox([2, 2], [i64::MAX, 0]),
            Err(Error::Invalid(_))
        ));
        assert_eq!(checked_bbox([2, 3], [1, 2]).unwrap().shape(), [2, 3]);
    }

    #[test]
    fn subset_equals_slice_of_full_array() {
        use crate::archive::json::JsonArchive;
        use crate::geom::Interval;
        use crate::model::MaskedImageModel;

        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/json/visit_image/visit_image-1.1.0-dp2.json"
        ))
        .unwrap();
        let archive = JsonArchive::open(&bytes).unwrap();
        let model: MaskedImageModel = archive.tree().unwrap().parse().unwrap();
        let image = Image::from_model(&model.image, &archive).unwrap();
        let [y0, x0] = image.bbox.start();
        let bbox = Bbox {
            y: Interval {
                start: y0 + 2,
                stop: y0 + 9,
            },
            x: Interval {
                start: x0 + 3,
                stop: x0 + 12,
            },
        };
        let sub = image.subset(&bbox).unwrap();
        assert_eq!(sub.bbox, bbox);
        assert_eq!(sub.unit, image.unit);
        let (ImageArray::F32(full), ImageArray::F32(part)) = (&image.array, &sub.array) else {
            panic!("expected F32");
        };
        assert_eq!(part, full.slice(ndarray::s![2..9, 3..12]));
        let outside = Bbox::from_shape([100, 100], [y0, x0]);
        assert!(matches!(image.subset(&outside), Err(Error::OutOfBounds(_))));
        let inverted = Bbox {
            y: Interval {
                start: y0 + 5,
                stop: y0 + 3,
            },
            x: bbox.x,
        };
        assert!(matches!(
            image.subset(&inverted),
            Err(Error::OutOfBounds(_))
        ));
    }
}
