//! The FITS backend: a JSON tree in a binary table plus images in HDUs.
//!
//! Python `tadpl` writes the primary HDU with `DATAMODL` and `FMTVER`, the
//! JSON tree as variable-length rows of a binary table named `JSON`, and each
//! array as an image HDU, tile-compressed or not.

use std::io::Cursor;

use fitsrs::hdu::data::bintable::data::BinaryTableData;
use fitsrs::hdu::data::bintable::tile_compressed::pixels::Pixels as TiledPixels;
use fitsrs::hdu::data::image::Pixels;
use fitsrs::hdu::header::{Header, Xtension};
use fitsrs::{Fits, HDU};
use ndarray::{ArrayD, IxDyn};

mod source;

use source::parse_source;

use super::{ArchiveFormat, ArchiveInfo, InputArchive, NdArray, TreeSource};
use crate::alloc::filled;
use crate::error::{Error, Result};
use crate::model::{ArrayModel, ArrayReference, ArraySource, NumberType, PointerModel};

/// Newest `FMTVER` of the FITS container layout this reader understands.
const SUPPORTED_FMTVER: i64 = 1;

/// Name of the binary table that holds the JSON tree.
const JSON_EXTNAME: &str = "JSON";

fn fits_error(e: impl std::fmt::Display) -> Error {
    Error::Fits(e.to_string())
}

/// Read a header value, which is `None` for an absent keyword when `T` is an `Option`.
fn get<'de, T: serde::Deserialize<'de>, X>(header: &'de Header<X>, key: &str) -> Result<T> {
    header
        .get_parsed(key)
        .map_err(|e| Error::Fits(format!("{key}: {e}")))
}

/// Place `(index, value)` pairs into a vector of `len` values.
///
/// Fails if the vector cannot be allocated, if an index is out of range or repeated,
/// or if a position is never written.
pub(crate) fn place_pixels<T: Copy + Default>(
    pixels: impl IntoIterator<Item = (usize, T)>,
    len: usize,
) -> Result<Vec<T>> {
    let mut values = filled(T::default(), len)?;
    let mut written = filled(false, len)?;
    let mut count = 0;
    for (index, value) in pixels {
        let slot = written
            .get_mut(index)
            .ok_or_else(|| Error::Invalid(format!("pixel index {index} is outside 0..{len}")))?;
        if std::mem::replace(slot, true) {
            return Err(Error::Invalid(format!("pixel index {index} appears twice")));
        }
        values[index] = value;
        count += 1;
    }
    if count != len {
        return Err(Error::Invalid(format!(
            "image has {count} pixels but {len} were expected"
        )));
    }
    Ok(values)
}

/// Layout and keywords of one HDU.
#[derive(Clone, Debug)]
pub(crate) struct HduInfo {
    /// Position among the file's HDUs; the primary HDU is 0.
    pub index: usize,
    /// `EXTNAME`, empty for the primary HDU.
    pub extname: String,
    /// `EXTVER`, 1 when absent.
    pub extver: i64,
    /// Byte offset of the data unit from the start of the file.
    pub data_offset: usize,
    /// `NAXIS1`: the width of an image or the byte length of a table row.
    pub naxis1: usize,
    /// `NAXIS2`: the height of an image or the number of table rows.
    pub naxis2: usize,
    /// `THEAP`, the offset of the heap from the start of the data unit.
    pub theap: Option<usize>,
    /// `TFORM1`, the format of a table's first column.
    pub tform1: Option<String>,
    /// Whether the HDU is a tile-compressed image.
    pub zimage: bool,
    /// `(ZTILE1, ZTILE2)` of a tile-compressed image.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "tiles are placed by pixel index")
    )]
    pub ztile: Option<[usize; 2]>,
    /// `(ZNAXIS1, ZNAXIS2)` of a tile-compressed image.
    pub znaxis: Option<[usize; 2]>,
    /// `BSCALE`, absent when the file does not scale the stored values.
    pub bscale: Option<f64>,
    /// `BZERO`, absent when the file does not offset the stored values.
    pub bzero: Option<f64>,
}

impl HduInfo {
    /// Whether `BSCALE` and `BZERO` change the stored values.
    fn is_scaled(&self) -> bool {
        self.bscale.is_some_and(|s| s != 1.0) || self.bzero.is_some_and(|z| z != 0.0)
    }
}

fn describe<X: Xtension>(index: usize, header: &Header<X>, data_offset: u64) -> Result<HduInfo> {
    let dimension =
        |key: &str| -> Result<usize> { Ok(get::<Option<usize>, X>(header, key)?.unwrap_or(0)) };
    let pair = |first: &str, second: &str, default2: Option<usize>| -> Result<Option<[usize; 2]>> {
        let first = get::<Option<usize>, X>(header, first)?;
        let second = get::<Option<usize>, X>(header, second)?.or(default2);
        Ok(first.zip(second).map(|(a, b)| [a, b]))
    };
    let zimage = get::<Option<bool>, X>(header, "ZIMAGE")?.unwrap_or(false);
    let znaxis = pair("ZNAXIS1", "ZNAXIS2", None)?;
    // Without ZTILE1 a tile spans a row, and without ZTILE2 it is one row high.
    let ztile = if zimage {
        let width = get::<Option<usize>, X>(header, "ZTILE1")?.or(znaxis.map(|z| z[0]));
        let height = get::<Option<usize>, X>(header, "ZTILE2")?.unwrap_or(1);
        width.map(|w| [w, height])
    } else {
        None
    };
    Ok(HduInfo {
        index,
        extname: get::<Option<String>, X>(header, "EXTNAME")?.unwrap_or_default(),
        extver: get::<Option<i64>, X>(header, "EXTVER")?.unwrap_or(1),
        data_offset: usize::try_from(data_offset)
            .map_err(|_| Error::Invalid("data unit offset exceeds the address space".into()))?,
        naxis1: dimension("NAXIS1")?,
        naxis2: dimension("NAXIS2")?,
        theap: get(header, "THEAP")?,
        tform1: get(header, "TFORM1")?,
        zimage,
        ztile,
        znaxis,
        bscale: get(header, "BSCALE")?,
        bzero: get(header, "BZERO")?,
    })
}

/// A FITS file held in memory.
pub(crate) struct FitsArchive<'a> {
    bytes: &'a [u8],
    hdus: Vec<HduInfo>,
    info: ArchiveInfo,
}

impl<'a> FitsArchive<'a> {
    /// Index every HDU and check the container stamp in the primary header.
    ///
    /// The checks follow Python's FITS backend in its order: `FMTVER` must be present,
    /// a `DATAMODL` that Python treats as true must pass [`ArchiveInfo::from_schema_url`],
    /// `FMTVER` must not be newer than this reader, and `DATAMODL` must be present.
    pub fn open(bytes: &'a [u8]) -> Result<Self> {
        let mut hdus = Vec::new();
        let mut stamp = None;
        for (index, hdu) in Fits::from_reader(Cursor::new(bytes)).enumerate() {
            let hdu = hdu.map_err(fits_error)?;
            let offset = hdu.get_data_unit_byte_offset();
            let info = match &hdu {
                HDU::Primary(h) | HDU::XImage(h) => {
                    if index == 0 {
                        let header = h.get_header();
                        stamp = Some((get(header, "DATAMODL")?, get(header, "FMTVER")?));
                    }
                    describe(index, h.get_header(), offset)?
                }
                HDU::XBinaryTable(h) => describe(index, h.get_header(), offset)?,
                HDU::XASCIITable(h) => describe(index, h.get_header(), offset)?,
            };
            hdus.push(info);
        }
        let (datamodl, fmtver): (Option<String>, Option<i64>) =
            stamp.ok_or_else(|| Error::Invalid("file has no primary HDU".into()))?;
        let fmtver = fmtver.ok_or_else(|| {
            Error::Invalid("This is not a tadpl FITS archive (no FMTVER card).".into())
        })?;
        let info = datamodl
            .filter(|url| !url.is_empty())
            .map(|url| ArchiveInfo::from_schema_url(ArchiveFormat::Fits, &url, Some(fmtver)))
            .transpose()?;
        if fmtver > SUPPORTED_FMTVER {
            return Err(Error::UnsupportedVersion {
                schema: "fits".into(),
                min_read_version: u64::try_from(fmtver).unwrap_or(u64::MAX),
                supported: SUPPORTED_FMTVER.unsigned_abs(),
            });
        }
        let info = info.ok_or_else(|| {
            Error::Invalid("This is not a tadpl FITS archive (no DATAMODL card).".into())
        })?;
        Ok(Self { bytes, hdus, info })
    }

    /// Find an HDU by `EXTNAME` and `EXTVER`; the primary HDU is `("", 1)`.
    pub fn hdu(&self, extname: &str, extver: i64) -> Result<&HduInfo> {
        self.hdus
            .iter()
            .find(|h| h.extname == extname && h.extver == extver)
            .ok_or_else(|| Error::Invalid(format!("no HDU named {extname:?} version {extver}")))
    }

    /// Read one row of the `JSON` table, a variable-length byte array.
    pub fn json_row(&self, row: usize) -> Result<String> {
        let table = self.hdu(JSON_EXTNAME, 1)?;
        let tform = table.tform1.as_deref().unwrap_or_default();
        if !(tform.starts_with("PB") || tform.starts_with("1PB")) {
            return Err(Error::Unsupported(format!(
                "JSON table column format {tform:?}"
            )));
        }
        if row >= table.naxis2 {
            return Err(Error::Invalid(format!(
                "JSON row {row} is outside the table's {} rows",
                table.naxis2
            )));
        }
        let truncated = || Error::Invalid("JSON table extends past the end of the file".into());
        let descriptor_at = row
            .checked_mul(table.naxis1)
            .and_then(|n| n.checked_add(table.data_offset))
            .ok_or_else(truncated)?;
        let descriptor = descriptor_at
            .checked_add(8)
            .and_then(|end| self.bytes.get(descriptor_at..end))
            .ok_or_else(truncated)?;
        let field = |range: std::ops::Range<usize>| {
            let raw = i32::from_be_bytes(descriptor[range].try_into().expect("four bytes"));
            usize::try_from(raw)
                .map_err(|_| Error::Invalid(format!("negative JSON row descriptor {raw}")))
        };
        let (count, offset) = (field(0..4)?, field(4..8)?);
        let heap_offset = match table.theap {
            Some(theap) => Some(theap),
            None => table.naxis1.checked_mul(table.naxis2),
        };
        let cell = heap_offset
            .and_then(|n| n.checked_add(table.data_offset))
            .and_then(|heap| heap.checked_add(offset))
            .and_then(|start| Some(start..start.checked_add(count)?))
            .and_then(|range| self.bytes.get(range))
            .ok_or_else(truncated)?;
        String::from_utf8(cell.to_vec())
            .map_err(|e| Error::Invalid(format!("JSON row {row} is not UTF-8: {e}")))
    }

    /// Read an image HDU as a two-dimensional array of its stored values.
    ///
    /// Integer images are returned as stored.
    /// An image whose `BSCALE` and `BZERO` change the stored values is unsupported.
    pub fn read_image(&self, extname: &str, extver: i64) -> Result<NdArray> {
        let info = self.hdu(extname, extver)?;
        if info.is_scaled() {
            return Err(Error::Unsupported(format!(
                "{extname}: images with BSCALE or BZERO"
            )));
        }
        let mut fits = Fits::from_reader(Cursor::new(self.bytes));
        let hdu = fits
            .nth(info.index)
            .ok_or_else(|| Error::Invalid(format!("HDU {} has vanished", info.index)))?
            .map_err(fits_error)?;
        match hdu {
            HDU::Primary(h) | HDU::XImage(h) => {
                let shape = [info.naxis2, info.naxis1];
                match fits.get_data(&h).pixels() {
                    Pixels::U8(it) => Ok(NdArray::U8(array(shape, it.collect())?)),
                    Pixels::I16(it) => Ok(NdArray::I16(array(shape, it.collect())?)),
                    Pixels::I32(it) => Ok(NdArray::I32(array(shape, it.collect())?)),
                    Pixels::F32(it) => Ok(NdArray::F32(array(shape, it.collect())?)),
                    Pixels::F64(it) => Ok(NdArray::F64(array(shape, it.collect())?)),
                    Pixels::I64(_) => Err(Error::Unsupported("64-bit integer images".into())),
                }
            }
            HDU::XBinaryTable(h) if info.zimage => {
                let [width, height] = info.znaxis.ok_or_else(|| {
                    Error::Invalid(format!("{extname}: tile-compressed image has no ZNAXIS1/2"))
                })?;
                let len = crate::alloc::element_count(&[height, width])?;
                let shape = [height, width];
                let BinaryTableData::TileCompressed(pixels) = fits.get_data(&h) else {
                    return Err(Error::Invalid(format!("{extname} is not tile-compressed")));
                };
                match pixels {
                    TiledPixels::U8(it) => Ok(NdArray::U8(array(shape, place_pixels(it, len)?)?)),
                    TiledPixels::I16(it) => Ok(NdArray::I16(array(shape, place_pixels(it, len)?)?)),
                    TiledPixels::I32(it) => Ok(NdArray::I32(array(shape, place_pixels(it, len)?)?)),
                    TiledPixels::F32(it) => Ok(NdArray::F32(array(shape, place_pixels(it, len)?)?)),
                    TiledPixels::F64(it) => Ok(NdArray::F64(array(shape, place_pixels(it, len)?)?)),
                }
            }
            _ => Err(Error::Invalid(format!("{extname} is not an image HDU"))),
        }
    }
}

/// Build a two-dimensional array from row-major values.
fn array<T>(shape: [usize; 2], values: Vec<T>) -> Result<ArrayD<T>> {
    ArrayD::from_shape_vec(IxDyn(&shape), values)
        .map_err(|e| Error::Invalid(format!("image data does not fill {shape:?}: {e}")))
}

impl InputArchive for FitsArchive<'_> {
    fn info(&self) -> &ArchiveInfo {
        &self.info
    }

    fn tree(&self) -> Result<TreeSource> {
        Ok(TreeSource::Json(self.json_row(0)?))
    }

    fn pointer(&self, pointer: &PointerModel) -> Result<TreeSource> {
        match pointer {
            PointerModel::Fits { row, .. } => Ok(TreeSource::Json(self.json_row(*row)?)),
            _ => Err(Error::Invalid(
                "a FITS archive can only follow FITS pointers".into(),
            )),
        }
    }

    /// Read a referenced array; an inline array is refused, as Python's FITS backend refuses it.
    fn get_array(&self, array: ArrayModel<'_>) -> Result<NdArray> {
        match array {
            ArrayModel::Reference(reference) => self.read_array(reference),
            ArrayModel::Inline(_) => Err(Error::Invalid(
                "Inline array found where a reference array was expected.".into(),
            )),
        }
    }

    fn read_array(&self, reference: &ArrayReference) -> Result<NdArray> {
        let ArraySource::Name(source) = &reference.source else {
            return Err(Error::Invalid(
                "a FITS archive cannot read a block-numbered array".into(),
            ));
        };
        let (extname, extver) = parse_source(source)?;
        let array = self.read_image(&extname, extver)?;
        let expected = match array {
            NdArray::U8(_) => NumberType::Uint8,
            NdArray::I16(_) => NumberType::Int16,
            NdArray::I32(_) => NumberType::Int32,
            NdArray::F32(_) => NumberType::Float32,
            NdArray::F64(_) => NumberType::Float64,
        };
        if expected != reference.datatype {
            return Err(Error::Invalid(format!(
                "{source} stores {expected:?} but the tree declares {:?}",
                reference.datatype
            )));
        }
        if array.shape() != reference.shape {
            return Err(Error::Invalid(format!(
                "{source} has shape {:?} but the tree declares {:?}",
                array.shape(),
                reference.shape
            )));
        }
        Ok(array)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use serde::Deserialize;

    use super::*;

    /// Allowed error of a de-quantized value, in multiples of the largest quantization step.
    ///
    /// Decoding differs from the reference only by single-precision rounding,
    /// which is far below the half-step error that quantization itself introduces.
    const LOSSY_TOLERANCE_STEPS: f64 = 1.0e-6;
    use crate::model::{ArrayData, MaskedImageModel, PlainArray, parse_tree};

    fn fixture(name: &str) -> Vec<u8> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/fits")
            .join(name);
        fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    #[derive(Deserialize)]
    struct RefPlane {
        values: Vec<Vec<f64>>,
        zscale_max: Option<f64>,
        /// Tiles of a quantized plane that the writer stored losslessly.
        #[serde(default)]
        lossless_tiles: Vec<RefTile>,
    }

    #[derive(Deserialize)]
    struct RefRange {
        start: usize,
        stop: usize,
    }

    /// Array-index bounds of one tile.
    #[derive(Deserialize)]
    struct RefTile {
        y: RefRange,
        x: RefRange,
    }

    impl RefTile {
        fn contains(&self, y: usize, x: usize) -> bool {
            (self.y.start..self.y.stop).contains(&y) && (self.x.start..self.x.stop).contains(&x)
        }
    }

    #[derive(Deserialize)]
    struct Reference {
        image: RefPlane,
        variance: RefPlane,
    }

    fn reference(stem: &str) -> Reference {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/reference")
            .join(format!("{stem}.json"));
        parse_tree(&fs::read_to_string(path).unwrap()).unwrap()
    }

    /// Replace the first occurrence of `from` with `to`, which must have the same length.
    fn patch(bytes: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
        assert_eq!(from.len(), to.len());
        let at = bytes
            .windows(from.len())
            .position(|w| w == from)
            .expect("pattern present");
        let mut out = bytes.to_vec();
        out[at..at + to.len()].copy_from_slice(to);
        out
    }

    #[test]
    fn place_pixels_reassembles_out_of_order_indices() {
        let pixels = [(2, 'c'), (0, 'a'), (3, 'd'), (1, 'b')];
        assert_eq!(place_pixels(pixels, 4).unwrap(), ['a', 'b', 'c', 'd']);
    }

    #[test]
    fn place_pixels_rejects_an_index_past_the_end() {
        assert!(matches!(
            place_pixels([(0, 1u8), (2, 2)], 2),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn place_pixels_rejects_a_repeated_index() {
        assert!(matches!(
            place_pixels([(0, 1u8), (0, 2), (1, 3)], 2),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn place_pixels_rejects_a_missing_pixel() {
        assert!(matches!(
            place_pixels([(0, 1u8), (2, 3)], 3),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn json_row_zero_is_the_tree() {
        let bytes = fixture("visit_image-1.1.0-dp2.fits");
        let archive = FitsArchive::open(&bytes).unwrap();
        let tree: MaskedImageModel = archive.tree().unwrap().parse().unwrap();
        assert_eq!(tree.image.yx0, [0, 0]);
        assert!(matches!(archive.json_row(1), Err(Error::Invalid(_))));
        assert_eq!(
            archive.info(),
            &ArchiveInfo::from_schema_url(
                ArchiveFormat::Fits,
                "https://images.lsst.io/schemas/visit_image-1.1.0",
                Some(1),
            )
            .unwrap()
        );
    }

    #[test]
    fn fits_tree_core_nodes_have_no_unknown_fields() {
        let mut count = 0;
        for entry in
            fs::read_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/fits")).unwrap()
        {
            let path = entry.unwrap().path();
            let bytes = fs::read(&path).unwrap();
            let archive = FitsArchive::open(&bytes).unwrap();
            let TreeSource::Json(text) = archive.tree().unwrap();
            let _: MaskedImageModel =
                parse_tree(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            count += 1;
        }
        assert!(count >= 15);
    }

    fn invalid_message(bytes: &[u8]) -> String {
        match FitsArchive::open(bytes) {
            Err(Error::Invalid(message)) => message,
            Err(other) => panic!("expected Error::Invalid, got {other:?}"),
            Ok(_) => panic!("expected Error::Invalid, got an archive"),
        }
    }

    #[test]
    fn every_fixture_tree_is_within_the_nesting_limit() {
        let mut count = 0;
        for entry in
            fs::read_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/fits")).unwrap()
        {
            let path = entry.unwrap().path();
            let bytes = fs::read(&path).unwrap();
            let archive = FitsArchive::open(&bytes).unwrap();
            let TreeSource::Json(text) = archive.tree().unwrap();
            let depth = crate::model::nesting_depth(&text);
            assert!(
                depth <= crate::model::MAX_NESTING_DEPTH,
                "{}: {depth}",
                path.display()
            );
            count += 1;
        }
        assert!(count >= 15);
    }

    #[test]
    fn container_checks() {
        let bytes = fixture("visit_image-1.1.0-dp2.fits");
        let no_datamodl = "This is not a tadpl FITS archive (no DATAMODL card).";
        let no_model = patch(&bytes, b"DATAMODL", b"XATAMODL");
        assert_eq!(invalid_message(&no_model), no_datamodl);
        let value = b"'https://images.lsst.io/schemas/visit_image-1.1.0' / Schema URL.";
        let mut blank = b"''".to_vec();
        blank.resize(value.len(), b' ');
        assert_eq!(invalid_message(&patch(&bytes, value, &blank)), no_datamodl);
        let no_fmtver = patch(&bytes, b"FMTVER  =", b"XMTVER  =");
        assert_eq!(
            invalid_message(&no_fmtver),
            "This is not a tadpl FITS archive (no FMTVER card)."
        );
        let card = b"FMTVER  =                    1";
        let newer = patch(&bytes, card, b"FMTVER  =                    2");
        assert!(matches!(
            FitsArchive::open(&newer),
            Err(Error::UnsupportedVersion { .. })
        ));
        assert!(matches!(
            FitsArchive::open(&patch(&newer, b"DATAMODL", b"XATAMODL")),
            Err(Error::UnsupportedVersion { .. })
        ));
    }

    #[test]
    fn datamodl_must_be_a_tadpl_schema_url() {
        let bytes = fixture("visit_image-1.1.0-dp2.fits");
        let url = b"https://images.lsst.io/schemas/visit_image-1.1.0";
        let foreign = patch(
            &bytes,
            url,
            b"https://images.lsst.io/schemax/visit_image-1.1.0",
        );
        let message = "Schema URL 'https://images.lsst.io/schemax/visit_image-1.1.0' does not \
                       have the required https://{host}/.../schemas/{name}-{version} form; \
                       this file was not written by tadpl.";
        assert_eq!(invalid_message(&foreign), message);
        let card = b"FMTVER  =                    1";
        let newer = patch(&foreign, card, b"FMTVER  =                    2");
        assert_eq!(invalid_message(&newer), message);
        let prefix = b"https://images.lsst.io/schemas/";
        let bare = patch(&bytes, prefix, &[b' '; 31]);
        let got = invalid_message(&bare);
        let want = format!(
            "Schema URL '{}visit_image-1.1.0' does not have",
            " ".repeat(31)
        );
        assert!(got.starts_with(&want), "{got}");
    }

    fn f32_image(archive: &FitsArchive, extname: &str) -> ndarray::ArrayD<f32> {
        match archive.read_image(extname, 1).unwrap() {
            NdArray::F32(a) => a,
            other => panic!("{extname} is not F32: {other:?}"),
        }
    }

    fn f64_image(archive: &FitsArchive, extname: &str) -> ndarray::ArrayD<f64> {
        match archive.read_image(extname, 1).unwrap() {
            NdArray::F64(a) => a,
            other => panic!("{extname} is not F64: {other:?}"),
        }
    }

    /// Whether two values are equal bit for bit, treating all NaNs as equal.
    fn bits_eq(got: f64, want: f64) -> bool {
        got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan())
    }

    /// Assert decoded values equal the reference bit for bit, treating all NaNs as equal.
    ///
    /// Values are compared as `f64`, to which `f32` widens exactly.
    fn assert_bitwise_eq<T: Copy + Into<f64>>(
        actual: &ndarray::ArrayD<T>,
        expected: &[Vec<f64>],
        what: &str,
    ) {
        assert_eq!(actual.shape(), [expected.len(), expected[0].len()]);
        for ((y, x), &got) in actual.indexed_iter().map(|(ix, v)| ((ix[0], ix[1]), v)) {
            let (got, want): (f64, f64) = (got.into(), expected[y][x]);
            assert!(
                bits_eq(got, want),
                "{what}[{y}][{x}]: got {got}, want {want}"
            );
        }
    }

    /// Assert decoded values of a quantized plane are within the quantization step of the
    /// reference, and equal to it bit for bit in the tiles stored losslessly.
    ///
    /// Exact zeros are blank pixels and must stay exact.
    fn assert_quantized_close<T: Copy + Into<f64>>(
        actual: &ndarray::ArrayD<T>,
        plane: &RefPlane,
        what: &str,
    ) {
        let tolerance = plane.zscale_max.unwrap() * LOSSY_TOLERANCE_STEPS;
        assert_eq!(actual.shape(), [plane.values.len(), plane.values[0].len()]);
        for ((y, x), &got) in actual.indexed_iter().map(|(ix, v)| ((ix[0], ix[1]), v)) {
            let (got, want): (f64, f64) = (got.into(), plane.values[y][x]);
            if plane.lossless_tiles.iter().any(|t| t.contains(y, x)) {
                assert!(
                    bits_eq(got, want),
                    "{what}[{y}][{x}]: got {got}, want {want}"
                );
            } else if want == 0.0 {
                assert_eq!(got.to_bits(), 0.0f64.to_bits(), "{what}[{y}][{x}]");
            } else {
                assert!(
                    (got - want).abs() <= tolerance,
                    "{what}[{y}][{x}]: got {got}, want {want}"
                );
            }
        }
    }

    #[test]
    fn images_match_reference_in_every_variant() {
        for suffix in ["", "-uncompressed", "-tiled", "-nan"] {
            let stem = format!("visit_image-1.1.0-dp2{suffix}");
            let bytes = fixture(&format!("{stem}.fits"));
            let archive = FitsArchive::open(&bytes).unwrap();
            let expected = reference(&stem);
            assert_bitwise_eq(&f32_image(&archive, "IMAGE"), &expected.image.values, &stem);
            assert_bitwise_eq(
                &f32_image(&archive, "VARIANCE"),
                &expected.variance.values,
                &stem,
            );
            let NdArray::I32(mask) = archive.read_image("MASK", 1).unwrap() else {
                panic!("{stem}: MASK is not I32");
            };
            assert_eq!(mask.shape(), [16, 16]);
        }
    }

    #[test]
    fn high_bit_mask_planes_read_exactly() {
        let bytes = fixture("masked_image-1.0.0-high-bits.fits");
        let archive = FitsArchive::open(&bytes).unwrap();
        let NdArray::I32(mask) = archive.read_image("MASK", 1).unwrap() else {
            panic!("the mask is not int32");
        };
        for ((y, x), &value) in mask
            .into_dimensionality::<ndarray::Ix2>()
            .unwrap()
            .indexed_iter()
        {
            let expected = match (y, x) {
                (1, 2) => (1 << 30) | 1,
                (0, 0) => 1 << 24,
                _ => 0,
            };
            assert_eq!(value, expected, "mask[{y}, {x}]");
        }
    }

    #[test]
    fn inline_arrays_are_refused_in_fits_archives() {
        use crate::model::{ArrayData, InlineArray, PlainArray};

        let bytes = fixture("visit_image-1.1.0-dp2.fits");
        let archive = FitsArchive::open(&bytes).unwrap();
        let tree: MaskedImageModel = archive.tree().unwrap().parse().unwrap();
        let inline: InlineArray =
            parse_tree(r#"{"data": [[1.0]], "datatype": "float32"}"#).unwrap();
        let message = "Inline array found where a reference array was expected.";
        let mut image = tree.clone();
        image.image.data = ArrayData::Inline(inline.clone());
        let mut mask = tree.clone();
        mask.mask.data = vec![PlainArray::Inline(inline)];
        for edited in [image, mask] {
            match crate::MaskedImage::from_model(&edited, &archive) {
                Err(Error::Invalid(got)) => assert_eq!(got, message),
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn huge_tiled_image_sizes_are_errors() {
        let bytes = fixture("visit_image-1.1.0-dp2-tiled.fits");
        let wide = patch(
            &bytes,
            b"ZNAXIS1 =                   16",
            b"ZNAXIS1 =           4000000000",
        );
        let huge = patch(
            &wide,
            b"ZNAXIS2 =                   16",
            b"ZNAXIS2 =           4000000000",
        );
        assert!(crate::MaskedImage::from_bytes(&huge).is_err());
        let archive = FitsArchive::open(&huge).unwrap();
        assert!(matches!(
            archive.read_image("IMAGE", 1),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn tiled_fixture_records_its_tile_shape() {
        let bytes = fixture("visit_image-1.1.0-dp2-tiled.fits");
        let archive = FitsArchive::open(&bytes).unwrap();
        let hdu = archive.hdu("IMAGE", 1).unwrap();
        assert!(hdu.zimage);
        assert_eq!(hdu.ztile, Some([7, 5]));
        assert_eq!(hdu.znaxis, Some([16, 16]));
    }

    #[test]
    fn lossy_images_agree_within_the_quantization_step() {
        let stem = "visit_image-1.1.0-dp2-lossy";
        let bytes = fixture(&format!("{stem}.fits"));
        let archive = FitsArchive::open(&bytes).unwrap();
        let expected = reference(stem);
        for (name, plane) in [("IMAGE", &expected.image), ("VARIANCE", &expected.variance)] {
            assert_quantized_close(&f32_image(&archive, name), plane, name);
        }
    }

    #[test]
    fn tiles_stored_in_gzip_compressed_data_read_exactly() {
        let stem = "visit_image-1.1.0-dp2-gzip-tile";
        let bytes = fixture(&format!("{stem}.fits"));
        let archive = FitsArchive::open(&bytes).unwrap();
        let expected = reference(stem);
        assert!(expected.image.lossless_tiles.is_empty());
        let [tile] = expected.variance.lossless_tiles.as_slice() else {
            panic!("the variance does not have exactly one lossless tile");
        };
        let in_tile: Vec<f64> = (tile.y.start..tile.y.stop)
            .flat_map(|y| (tile.x.start..tile.x.stop).map(move |x| (y, x)))
            .map(|(y, x)| expected.variance.values[y][x])
            .collect();
        assert!(in_tile.contains(&f64::INFINITY));
        assert!(in_tile.iter().any(|v| v.is_nan()));
        for (name, plane) in [("IMAGE", &expected.image), ("VARIANCE", &expected.variance)] {
            assert_quantized_close(&f32_image(&archive, name), plane, name);
        }
    }

    #[test]
    fn float64_tiles_read_at_double_precision() {
        let stem = "masked_image-1.0.0-float64";
        let bytes = fixture(&format!("{stem}.fits"));
        let archive = FitsArchive::open(&bytes).unwrap();
        let expected = reference(stem);
        for (name, plane) in [("IMAGE", &expected.image), ("VARIANCE", &expected.variance)] {
            assert!(
                plane
                    .values
                    .iter()
                    .flatten()
                    .any(|&v| f64::from(v as f32) != v),
                "{name}: every reference value is exact in f32"
            );
            assert_bitwise_eq(&f64_image(&archive, name), &plane.values, name);
        }
    }

    #[test]
    fn quantized_float64_tiles_agree_within_the_quantization_step() {
        let stem = "masked_image-1.0.0-float64-lossy";
        let bytes = fixture(&format!("{stem}.fits"));
        let archive = FitsArchive::open(&bytes).unwrap();
        let expected = reference(stem);
        // Rounding the variance to f32 moves some values by more than the tolerance.
        let variance = &expected.variance;
        let tolerance = variance.zscale_max.unwrap() * LOSSY_TOLERANCE_STEPS;
        assert!(
            variance
                .values
                .iter()
                .flatten()
                .any(|&v| (f64::from(v as f32) - v).abs() > tolerance)
        );
        for (name, plane) in [("IMAGE", &expected.image), ("VARIANCE", variance)] {
            assert_quantized_close(&f64_image(&archive, name), plane, name);
        }
    }

    #[test]
    fn read_array_checks_the_declared_shape() {
        let bytes = fixture("visit_image-1.1.0-dp2.fits");
        let archive = FitsArchive::open(&bytes).unwrap();
        let reference = |source, shape| ArrayReference {
            source,
            shape,
            datatype: NumberType::Float32,
            byteorder: None,
        };
        let ok = reference(ArraySource::Name("fits:IMAGE".into()), vec![16, 16]);
        assert_eq!(archive.read_array(&ok).unwrap().shape(), [16, 16]);
        let wrong = reference(ArraySource::Name("fits:IMAGE".into()), vec![16, 15]);
        assert!(matches!(archive.read_array(&wrong), Err(Error::Invalid(_))));
        let block = reference(ArraySource::Block(0), vec![16, 16]);
        assert!(matches!(archive.read_array(&block), Err(Error::Invalid(_))));
    }

    #[test]
    fn scaled_images_are_unsupported() {
        for name in [
            "visit_image-1.1.0-dp2-uncompressed.fits",
            "visit_image-1.1.0-dp2-tiled.fits",
        ] {
            let bytes = fixture(name);
            for (from, to) in [
                (
                    &b"MJDREF  =                  0.0"[..],
                    &b"BZERO   =                  5.0"[..],
                ),
                (
                    &b"MJDREF  =                  0.0"[..],
                    &b"BZERO   =                32768"[..],
                ),
                (
                    &b"CDELT2  =                  1.0"[..],
                    &b"BSCALE  =                  2.0"[..],
                ),
            ] {
                let patched = patch(&bytes, from, to);
                let archive = FitsArchive::open(&patched).unwrap();
                assert!(
                    matches!(archive.read_image("IMAGE", 1), Err(Error::Unsupported(_))),
                    "{name}: {}",
                    String::from_utf8_lossy(to)
                );
                assert!(archive.read_image("MASK", 1).is_ok());
            }
            let identity = patch(
                &bytes,
                b"MJDREF  =                  0.0",
                b"BZERO   =                    0",
            );
            let archive = FitsArchive::open(&identity).unwrap();
            assert!(archive.read_image("IMAGE", 1).is_ok(), "{name}");
        }
    }

    #[test]
    fn read_array_checks_the_declared_datatype() {
        let bytes = fixture("visit_image-1.1.0-dp2.fits");
        let archive = FitsArchive::open(&bytes).unwrap();
        let reference = ArrayReference {
            source: ArraySource::Name("fits:IMAGE".into()),
            shape: vec![16, 16],
            datatype: NumberType::Int32,
            byteorder: None,
        };
        assert!(matches!(
            archive.read_array(&reference),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn every_fixture_array_reference_reads() {
        let mut count = 0;
        for entry in
            fs::read_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/fits")).unwrap()
        {
            let path = entry.unwrap().path();
            let bytes = fs::read(&path).unwrap();
            let archive = FitsArchive::open(&bytes).unwrap();
            let tree: MaskedImageModel = archive.tree().unwrap().parse().unwrap();
            let mut references = Vec::new();
            match &tree.image.data {
                ArrayData::ReferenceQuantity { value, .. } | ArrayData::Reference(value) => {
                    references.push(value)
                }
                _ => {}
            }
            match &tree.variance.data {
                ArrayData::ReferenceQuantity { value, .. } | ArrayData::Reference(value) => {
                    references.push(value)
                }
                _ => {}
            }
            for plane in &tree.mask.data {
                if let PlainArray::Reference(value) = plane {
                    references.push(value);
                }
            }
            assert!(!references.is_empty(), "{}", path.display());
            for reference in references {
                archive
                    .read_array(reference)
                    .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                count += 1;
            }
        }
        assert!(count >= 45);
    }

    #[test]
    fn header_sizes_that_overflow_are_invalid() {
        let table = |naxis1, naxis2, theap| HduInfo {
            index: 0,
            extname: JSON_EXTNAME.into(),
            extver: 1,
            data_offset: 0,
            naxis1,
            naxis2,
            theap,
            tform1: Some("1PB".into()),
            zimage: false,
            ztile: None,
            znaxis: None,
            bscale: None,
            bzero: None,
        };
        let archive = |hdu| FitsArchive {
            bytes: &[0; 64],
            hdus: vec![hdu],
            info: ArchiveInfo::from_schema_url(
                ArchiveFormat::Fits,
                "https://images.lsst.io/schemas/visit_image-1.0.0",
                Some(1),
            )
            .unwrap(),
        };
        // Row offset overflows.
        assert!(matches!(
            archive(table(usize::MAX, 2, None)).json_row(1),
            Err(Error::Invalid(_))
        ));
        // The default heap offset overflows.
        assert!(matches!(
            archive(table(usize::MAX, 2, None)).json_row(0),
            Err(Error::Invalid(_))
        ));
        // The descriptor sits at the very end of the address space.
        let mut at_end = table(usize::MAX, 2, Some(0));
        at_end.data_offset = usize::MAX - 4;
        assert!(matches!(
            archive(at_end).json_row(0),
            Err(Error::Invalid(_))
        ));
        // The heap offset overflows.
        assert!(matches!(
            archive(table(8, 1, Some(usize::MAX))).json_row(0),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn non_fits_pointers_are_invalid() {
        let bytes = fixture("visit_image-1.1.0-dp2.fits");
        let archive = FitsArchive::open(&bytes).unwrap();
        let pointer = PointerModel::Json {
            reference: "#/image".into(),
        };
        assert!(matches!(archive.pointer(&pointer), Err(Error::Invalid(_))));
    }
}
