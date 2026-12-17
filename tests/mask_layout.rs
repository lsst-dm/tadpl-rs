//! The in-memory mask of every FITS fixture has Python's layout.

use tadpl::model::NumberType;
use tadpl::{MaskArray, MaskedImage};

/// Python's `Mask` for each fixture: array shape, dtype, the sum of each element of the
/// last axis over all pixels, and `(name, index, mask)` of each plane's `MaskSchema.bit`.
///
/// The values were printed by reading each fixture with `tadpl.MaskedImage.read`.
struct Layout {
    file: &'static str,
    shape: (usize, usize, usize),
    dtype: NumberType,
    sums: &'static [i64],
    bits: &'static str,
}

const DP2_BITS: &str = "BAD:0:1 COSMIC_RAY:0:2 CROSSTALK:0:4 DETECTED:0:8 DETECTION_EDGE:0:16 \
    INTERPOLATED:0:32 ITL_DIP:0:64 NOT_DEBLENDED:0:128 NO_DATA:1:1 PARTLY_VIGNETTED:1:2 \
    SATURATED:1:4 SPIKE:1:8 SUSPECT:1:16 VIGNETTED:1:32";
const DP1_BITS: &str = "BAD:0:1 COSMIC_RAY:0:2 CROSSTALK:0:4 DETECTED:0:8 DETECTION_EDGE:0:16 \
    INTERPOLATED:0:32 ITL_DIP:0:64 NOT_DEBLENDED:0:128 NO_DATA:1:1 SATURATED:1:2 SUSPECT:1:4 \
    VIGNETTED:1:8";
const CELL_BITS: &str = "NO_DATA:0:1 INTERPOLATED:0:2 COSMIC_RAY:0:4 SATURATED:0:8 \
    DETECTION_EDGE:0:16 CLIPPED:0:32 REJECTED:0:64 DETECTED:0:128 INEXACT_PSF:1:1";
const DIFF_BITS: &str = "BAD:0:1 SATURATED:0:2 INTERPOLATED:0:4 COSMIC_RAY:0:8 \
    DETECTION_EDGE:0:16 DETECTED:0:32 SUSPECT:0:64 NO_DATA:0:128 VIGNETTED:1:1 \
    PARTLY_VIGNETTED:1:2 CROSSTALK:1:4 ITL_DIP:1:8 NOT_DEBLENDED:1:16 SPIKE:1:32 \
    UNMASKED_NAN:1:64 DETECTED_NEGATIVE:1:128 SAT_TEMPLATE:2:1 HIGH_VARIANCE:2:2 STREAK:2:4";
const REAL_VISIT_BITS: &str = "BAD:0:1 SATURATED:0:2 INTERPOLATED:0:4 COSMIC_RAY:0:8 \
    DETECTION_EDGE:0:16 DETECTED:0:32 SUSPECT:0:64 NO_DATA:0:128 VIGNETTED:1:1 \
    PARTLY_VIGNETTED:1:2 CROSSTALK:1:4 ITL_DIP:1:8 NOT_DEBLENDED:1:16 SPIKE:1:32 \
    UNMASKED_NAN:1:64";
const HIGH_BITS: &str = "P00:0:1 P01:0:2 P02:0:4 P03:0:8 P04:0:16 P05:0:32 P06:0:64 \
    P07:0:128 P08:0:256 P09:0:512 P10:0:1024 P11:0:2048 P12:0:4096 P13:0:8192 P14:0:16384 \
    P15:0:32768 P16:0:65536 P17:0:131072 P18:0:262144 P19:0:524288 P20:0:1048576 \
    P21:0:2097152 P22:0:4194304 P23:0:8388608 P24:0:16777216 P25:0:33554432 \
    P26:0:67108864 P27:0:134217728 P28:0:268435456 P29:0:536870912 P30:0:1073741824";

const fn uint8(
    file: &'static str,
    shape: (usize, usize, usize),
    sums: &'static [i64],
    bits: &'static str,
) -> Layout {
    Layout {
        file,
        shape,
        dtype: NumberType::Uint8,
        sums,
        bits,
    }
}

const LAYOUTS: &[Layout] = &[
    uint8(
        "cell_coadd-1.0.0-as_shipped.fits",
        (12, 12, 2),
        &[2020, 5],
        CELL_BITS,
    ),
    uint8(
        "cell_coadd-1.0.0-canonical.fits",
        (12, 12, 2),
        &[2020, 5],
        CELL_BITS,
    ),
    uint8(
        "cell_coadd-1.0.0-dp2.fits",
        (12, 12, 2),
        &[2020, 5],
        CELL_BITS,
    ),
    uint8(
        "difference_image-1.0.0-dp2.fits",
        (16, 16, 3),
        &[3870, 0, 0],
        DIFF_BITS,
    ),
    uint8(
        "difference_image-1.1.0-dp2.fits",
        (16, 16, 3),
        &[3870, 0, 0],
        DIFF_BITS,
    ),
    uint8(
        "difference_image-1.2.0-dp2.fits",
        (16, 16, 3),
        &[3870, 0, 0],
        DIFF_BITS,
    ),
    uint8(
        "difference_image-1.3.0-dp2.fits",
        (16, 16, 3),
        &[3870, 0, 0],
        DIFF_BITS,
    ),
    uint8(
        "difference_image-1.3.0-template_inputs.fits",
        (16, 16, 3),
        &[3870, 0, 0],
        DIFF_BITS,
    ),
    uint8(
        "masked_image-1.0.0-float64-lossy.fits",
        (16, 16, 2),
        &[10009, 0],
        DP2_BITS,
    ),
    uint8(
        "masked_image-1.0.0-float64.fits",
        (16, 16, 2),
        &[10009, 0],
        DP2_BITS,
    ),
    Layout {
        file: "masked_image-1.0.0-high-bits.fits",
        shape: (4, 4, 1),
        dtype: NumberType::Int32,
        sums: &[1090519041],
        bits: HIGH_BITS,
    },
    uint8("masked_image-1.0.0.fits", (4, 4, 1), &[0], "BAD:0:1"),
    uint8(
        "real-deep_coadd_5063_15_r_lsst_cells_v2_LSSTCam_runs_DRP_DP2_v30_0_8_DM-55060_deep_coadd_rewrite_20260618T031503Z.fits",
        (12, 12, 2),
        &[4112, 1],
        CELL_BITS,
    ),
    uint8(
        "real-visit_image_LSSTCam_r_r_57_2025042400172_R01_S01_LSSTCam_runs_DRP_DP2_v30_0_11_DM-55926_visit_image_rewrite_20260828T205140Z.fits",
        (16, 16, 2),
        &[4825, 512],
        REAL_VISIT_BITS,
    ),
    uint8(
        "visit_image-1.0.0-dp1.fits",
        (16, 16, 2),
        &[9210, 0],
        DP1_BITS,
    ),
    uint8(
        "visit_image-1.0.0-dp2.fits",
        (16, 16, 2),
        &[10009, 0],
        DP2_BITS,
    ),
    uint8("visit_image-1.0.0.fits", (4, 4, 1), &[0], "BAD:0:1"),
    uint8(
        "visit_image-1.1.0-dp1.fits",
        (16, 16, 2),
        &[9210, 0],
        DP1_BITS,
    ),
    uint8(
        "visit_image-1.1.0-dp2-gzip-tile.fits",
        (16, 16, 2),
        &[10009, 0],
        DP2_BITS,
    ),
    uint8(
        "visit_image-1.1.0-dp2-lossy.fits",
        (16, 16, 2),
        &[10009, 0],
        DP2_BITS,
    ),
    uint8(
        "visit_image-1.1.0-dp2-nan.fits",
        (16, 16, 2),
        &[10009, 0],
        DP2_BITS,
    ),
    uint8(
        "visit_image-1.1.0-dp2-tiled.fits",
        (16, 16, 2),
        &[10009, 0],
        DP2_BITS,
    ),
    uint8(
        "visit_image-1.1.0-dp2-uncompressed.fits",
        (16, 16, 2),
        &[10009, 0],
        DP2_BITS,
    ),
    uint8(
        "visit_image-1.1.0-dp2.fits",
        (16, 16, 2),
        &[10009, 0],
        DP2_BITS,
    ),
    uint8("visit_image-1.1.0.fits", (4, 4, 1), &[0], "BAD:0:1"),
];

/// Sum of each element of the last axis over all pixels.
fn sums(array: &MaskArray) -> Vec<i64> {
    fn sum<T: Copy + Into<i64>>(a: &ndarray::Array3<T>) -> Vec<i64> {
        a.axis_iter(ndarray::Axis(2))
            .map(|lane| lane.iter().map(|&v| v.into()).sum())
            .collect()
    }
    match array {
        MaskArray::U8(a) => sum(a),
        MaskArray::I32(a) => sum(a),
        other => panic!("unexpected mask type {:?}", other.dtype()),
    }
}

#[test]
fn every_fixture_mask_has_pythons_layout() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/fits");
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    let listed: Vec<&str> = LAYOUTS.iter().map(|l| l.file).collect();
    assert_eq!(files, listed);
    for layout in LAYOUTS {
        let mi = MaskedImage::read(format!("{dir}/{}", layout.file)).unwrap();
        let mask = mi.mask();
        let what = layout.file;
        assert_eq!(mask.array().dim(), layout.shape, "{what}");
        assert_eq!(mask.array().dtype(), layout.dtype, "{what}");
        assert_eq!(mask.schema().dtype(), layout.dtype, "{what}");
        assert_eq!(mask.schema().mask_size(), layout.shape.2, "{what}");
        assert_eq!(sums(mask.array()), layout.sums, "{what}");
        let bits: Vec<String> = mask
            .planes()
            .iter()
            .flatten()
            .map(|p| {
                let bit = mask.schema().bit(&p.name).unwrap();
                format!("{}:{}:{}", p.name, bit.index(), bit.mask())
            })
            .collect();
        assert_eq!(
            bits.join(" "),
            layout.bits.split_whitespace().collect::<Vec<_>>().join(" "),
            "{what}"
        );
    }
}
