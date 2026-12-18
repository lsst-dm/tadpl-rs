//! Format-neutral access to the JSON tree and arrays of a `tadpl` file.

#[cfg(feature = "fits")]
pub(crate) mod fits;
mod info;
#[cfg(feature = "json")]
pub(crate) mod json;
mod url;

pub use info::ArchiveInfo;

use ndarray::{ArrayD, IxDyn};
use serde::de::DeserializeOwned;

use crate::error::{Error, Result};
use crate::model::{
    ArrayModel, ArrayReference, InlineArray, Nested, NumberType, PointerModel, parse_tree,
};

/// Container format of an archive.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFormat {
    /// A FITS file.
    Fits,
    /// A JSON document.
    Json,
}

/// Serialized tree text, not yet parsed.
#[non_exhaustive]
#[derive(Clone, Debug)]
pub enum TreeSource {
    /// JSON text.
    Json(String),
}

impl TreeSource {
    /// Parse the tree into a model type.
    pub fn parse<T: DeserializeOwned>(&self) -> Result<T> {
        match self {
            TreeSource::Json(text) => parse_tree(text),
        }
    }
}

/// Pixel values read from an archive, in row-major order.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub enum NdArray {
    /// Unsigned 8-bit integers.
    U8(ArrayD<u8>),
    /// Signed 16-bit integers.
    I16(ArrayD<i16>),
    /// Signed 32-bit integers.
    I32(ArrayD<i32>),
    /// 32-bit floats.
    F32(ArrayD<f32>),
    /// 64-bit floats.
    F64(ArrayD<f64>),
}

impl NdArray {
    /// The array's shape.
    pub fn shape(&self) -> &[usize] {
        match self {
            NdArray::U8(a) => a.shape(),
            NdArray::I16(a) => a.shape(),
            NdArray::I32(a) => a.shape(),
            NdArray::F32(a) => a.shape(),
            NdArray::F64(a) => a.shape(),
        }
    }
}

/// Read access to an archive, mirroring Python's `InputArchive`.
pub trait InputArchive {
    /// What the archive says about itself.
    fn info(&self) -> &ArchiveInfo;
    /// The root of the JSON tree.
    fn tree(&self) -> Result<TreeSource>;
    /// The tree a pointer refers to.
    fn pointer(&self, pointer: &PointerModel) -> Result<TreeSource>;
    /// Read an array stored outside the tree.
    fn read_array(&self, reference: &ArrayReference) -> Result<NdArray>;
    /// Read the array of an array node, as Python's `InputArchive.get_array` does.
    ///
    /// Every array the crate reads goes through this method.
    /// The provided method decodes inline values and sends references to
    /// [`InputArchive::read_array`]; a backend that refuses one kind, as Python's FITS
    /// backend refuses inline arrays, overrides it.
    fn get_array(&self, array: ArrayModel<'_>) -> Result<NdArray> {
        match array {
            ArrayModel::Inline(inline) => decode_inline(inline),
            ArrayModel::Reference(reference) => self.read_array(reference),
        }
    }
}

/// Every FITS file starts with this card keyword and value indicator.
const FITS_MAGIC: &[u8] = b"SIMPLE  =";

/// Open an archive, choosing the backend from the leading bytes.
pub fn open_archive(bytes: &[u8]) -> Result<Box<dyn InputArchive + '_>> {
    if bytes.starts_with(FITS_MAGIC) {
        #[cfg(feature = "fits")]
        return Ok(Box::new(fits::FitsArchive::open(bytes)?));
        #[cfg(not(feature = "fits"))]
        return Err(Error::Unsupported(
            "this build cannot read FITS files".into(),
        ));
    }
    match bytes.iter().find(|b| !b.is_ascii_whitespace()) {
        Some(b'{') => {
            #[cfg(feature = "json")]
            return Ok(Box::new(json::JsonArchive::open(bytes)?));
            #[cfg(not(feature = "json"))]
            return Err(Error::Unsupported(
                "this build cannot read JSON archives".into(),
            ));
        }
        _ => Err(Error::Invalid("not a FITS file or a JSON document".into())),
    }
}

/// Decode an array written into the tree.
///
/// The array may have any rank but must be rectangular.
/// Only `uint8`, `int16`, `int32`, `float32` and `float64` are supported.
pub(crate) fn decode_inline(array: &InlineArray) -> Result<NdArray> {
    let shape = array.shape();
    let mut flat = Vec::new();
    for item in &array.data {
        flatten(item, &shape[1..], &mut flat)?;
    }
    let shape = IxDyn(&shape);
    let invalid = |e: ndarray::ShapeError| Error::Invalid(format!("inline array: {e}"));
    Ok(match array.datatype {
        NumberType::Uint8 => {
            NdArray::U8(ArrayD::from_shape_vec(shape, integers(&flat)?).map_err(invalid)?)
        }
        NumberType::Int16 => {
            NdArray::I16(ArrayD::from_shape_vec(shape, integers(&flat)?).map_err(invalid)?)
        }
        NumberType::Int32 => {
            NdArray::I32(ArrayD::from_shape_vec(shape, integers(&flat)?).map_err(invalid)?)
        }
        NumberType::Float32 => NdArray::F32(
            ArrayD::from_shape_vec(shape, flat.iter().map(|&v| v as f32).collect())
                .map_err(invalid)?,
        ),
        NumberType::Float64 => NdArray::F64(ArrayD::from_shape_vec(shape, flat).map_err(invalid)?),
        other => {
            return Err(Error::Unsupported(format!(
                "inline arrays of type {other:?}"
            )));
        }
    })
}

/// Append the numbers of `item` to `flat`, checking that its nesting matches `shape`.
fn flatten(item: &Nested, shape: &[usize], flat: &mut Vec<f64>) -> Result<()> {
    match (item, shape.split_first()) {
        (Nested::List(items), Some((&len, rest))) if items.len() == len => {
            items.iter().try_for_each(|i| flatten(i, rest, flat))
        }
        (Nested::Num(v), None) => {
            flat.push(*v);
            Ok(())
        }
        (Nested::Bool(v), None) => {
            flat.push(f64::from(u8::from(*v)));
            Ok(())
        }
        _ => Err(Error::Invalid("inline array is not rectangular".into())),
    }
}

/// Convert numbers to an integer type, which must represent each exactly.
fn integers<T: TryFrom<i64>>(values: &[f64]) -> Result<Vec<T>> {
    values
        .iter()
        .map(|&v| {
            // The cast saturates, so an out-of-range value fails the conversion.
            let integer = (v.fract() == 0.0)
                .then_some(v as i64)
                .and_then(|i| T::try_from(i).ok());
            integer.ok_or_else(|| {
                Error::Invalid(format!(
                    "inline value {v} does not fit the array's integer type"
                ))
            })
        })
        .collect()
}

/// An archive with no tree and no stored arrays, for tests whose models hold inline arrays only.
#[cfg(test)]
pub(crate) struct InlineOnly {
    info: ArchiveInfo,
}

#[cfg(test)]
impl InlineOnly {
    pub(crate) fn new() -> InlineOnly {
        InlineOnly {
            info: ArchiveInfo::from_schema_url(
                ArchiveFormat::Json,
                "https://images.lsst.io/schemas/masked_image-1.0.0",
                None,
            )
            .expect("a valid schema URL"),
        }
    }
}

#[cfg(test)]
impl InputArchive for InlineOnly {
    fn info(&self) -> &ArchiveInfo {
        &self.info
    }

    fn tree(&self) -> Result<TreeSource> {
        Err(Error::Unsupported("this archive has no tree".into()))
    }

    fn pointer(&self, _pointer: &PointerModel) -> Result<TreeSource> {
        Err(Error::Unsupported("this archive has no pointers".into()))
    }

    fn read_array(&self, _reference: &ArrayReference) -> Result<NdArray> {
        Err(Error::Unsupported(
            "this archive has no stored arrays".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::parse_tree;

    #[test]
    fn open_archive_sniffs_the_format() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/fits/visit_image-1.1.0-dp2.fits"
        );
        let bytes = std::fs::read(path).unwrap();
        let fits = open_archive(&bytes).map(|archive| archive.info().format());
        if cfg!(feature = "fits") {
            assert_eq!(fits.unwrap(), ArchiveFormat::Fits);
        } else {
            assert!(matches!(fits, Err(Error::Unsupported(_))));
        }
        assert!(matches!(
            open_archive(b"not a tadpl file"),
            Err(Error::Invalid(_))
        ));
        let json = open_archive(b"  {\"a\": 1}");
        if cfg!(feature = "json") {
            assert!(matches!(json, Err(Error::Invalid(_))));
        } else {
            assert!(matches!(json, Err(Error::Unsupported(_))));
        }
    }

    #[test]
    fn decode_inline_keeps_rank() {
        let inline: InlineArray =
            parse_tree(r#"{"data": [[[1, 2]], [[3, 4]]], "datatype": "uint8"}"#).unwrap();
        let NdArray::U8(a) = decode_inline(&inline).unwrap() else {
            panic!("expected U8");
        };
        assert_eq!(a.shape(), &[2, 1, 2]);
        assert_eq!(a.iter().copied().collect::<Vec<_>>(), [1, 2, 3, 4]);
        let ragged: InlineArray =
            parse_tree(r#"{"data": [[1, 2], [3]], "datatype": "uint8"}"#).unwrap();
        assert!(matches!(decode_inline(&ragged), Err(Error::Invalid(_))));
        let fractional: InlineArray =
            parse_tree(r#"{"data": [1.5], "datatype": "int16"}"#).unwrap();
        assert!(matches!(decode_inline(&fractional), Err(Error::Invalid(_))));
        let wide: InlineArray = parse_tree(r#"{"data": [1], "datatype": "uint64"}"#).unwrap();
        assert!(matches!(decode_inline(&wide), Err(Error::Unsupported(_))));
    }
}
