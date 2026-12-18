//! Reference data and comparison helpers shared by the integration tests.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use serde::Deserialize;
use tadpl::{Image, ImageArray, MaskedImage};

/// Quantization steps by which a lossy-compressed plane may differ from its reference.
///
/// Decoding differs from the reference only by single-precision rounding,
/// which is far below the half-step error that quantization itself introduces.
const LOSSY_TOLERANCE_STEPS: f64 = 1.0e-6;

/// One milliarcsecond in radians.
const MAS: f64 = std::f64::consts::PI / (180.0 * 3600.0 * 1000.0);

/// Largest accepted pixel-position error of a sky-to-pixel round trip.
const PIXEL_TOLERANCE: f64 = 0.005;

#[derive(Deserialize)]
pub struct RefInterval {
    pub start: i64,
    pub stop: i64,
}

#[derive(Deserialize)]
pub struct RefBbox {
    pub y: RefInterval,
    pub x: RefInterval,
}

#[derive(Deserialize)]
pub struct RefDataModel {
    pub name: String,
    pub version: String,
}

#[derive(Deserialize)]
pub struct RefPlane {
    pub unit: Option<String>,
    /// NumPy's name for the element type, `float32` or `float64`.
    pub dtype: String,
    pub values: Vec<Vec<f64>>,
    pub zscale_max: Option<f64>,
    /// Tiles of a quantized plane that the writer stored losslessly.
    #[serde(default)]
    pub lossless_tiles: Vec<RefTile>,
}

/// Array-index bounds of one tile of a compressed image.
#[derive(Deserialize)]
pub struct RefTile {
    pub y: RefInterval,
    pub x: RefInterval,
}

impl RefTile {
    /// Whether the tile holds the array index `(y, x)`.
    pub fn contains(&self, y: usize, x: usize) -> bool {
        let inside =
            |range: &RefInterval, i: usize| (range.start..range.stop).contains(&(i as i64));
        inside(&self.y, y) && inside(&self.x, x)
    }
}

#[derive(Deserialize)]
pub struct RefPlaneInfo {
    pub name: String,
    pub description: String,
}

#[derive(Deserialize)]
pub struct RefMask {
    pub planes: Vec<Option<RefPlaneInfo>>,
    pub bits: BTreeMap<String, Vec<Vec<u8>>>,
}

#[derive(Deserialize)]
pub struct RefSky {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub ra: Vec<f64>,
    pub dec: Vec<f64>,
}

/// What the Python writer recorded about one FITS fixture.
#[derive(Deserialize)]
pub struct Reference {
    pub fits: String,
    pub data_model: RefDataModel,
    pub bbox: RefBbox,
    pub image: RefPlane,
    pub variance: RefPlane,
    pub mask: RefMask,
    pub sky: Option<RefSky>,
}

pub fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

pub fn load_reference(stem: &str) -> Reference {
    let path = data_dir().join("reference").join(format!("{stem}.json"));
    tadpl::model::parse_tree(&fs::read_to_string(&path).unwrap()).unwrap_or_else(|e| {
        panic!("{}: {e}", path.display());
    })
}

/// Every reference file, ordered by name.
pub fn references() -> Vec<Reference> {
    let mut paths: Vec<_> = fs::read_dir(data_dir().join("reference"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|p| load_reference(p.file_stem().unwrap().to_str().unwrap()))
        .collect()
}

/// Assert a decoded value is bitwise equal to the reference, treating all NaNs as equal.
///
/// `got` is the decoded value widened to `f64`, which is exact for `f32`.
pub fn assert_bits_eq(got: f64, want: f64, what: &str) {
    assert!(
        got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
        "{what}: got {got}, want {want}"
    );
}

/// Assert a decoded value of a quantized plane is within `tolerance` of the reference.
///
/// Exact zeros are blank pixels and must stay exact.
pub fn assert_quantized_close(got: f64, want: f64, tolerance: f64, what: &str) {
    if want == 0.0 {
        assert_eq!(got.to_bits(), 0.0f64.to_bits(), "{what}");
    } else {
        assert!(
            (got - want).abs() <= tolerance,
            "{what}: got {got}, want {want}"
        );
    }
}

/// Assert two sky positions in radians are within `tolerance` of each other on the sky.
pub fn assert_angles_close(ra: f64, dec: f64, want_ra: f64, want_dec: f64, tolerance: f64) {
    let two_pi = std::f64::consts::TAU;
    let dra = (ra - want_ra + std::f64::consts::PI).rem_euclid(two_pi) - std::f64::consts::PI;
    assert!(
        (dra * want_dec.cos()).abs() <= tolerance && (dec - want_dec).abs() <= tolerance,
        "sky position ({ra}, {dec}) differs from ({want_ra}, {want_dec}) by more than {tolerance} rad"
    );
}

/// Check a plane against its reference: bit for bit, or within the quantization step in the
/// quantized tiles of a quantized plane.
fn check_plane(image: &Image, plane: &RefPlane, what: &str) {
    assert_eq!(image.unit(), plane.unit.as_deref(), "{what} unit");
    let values = match (image.array(), plane.dtype.as_str()) {
        (ImageArray::F32(array), "float32") => array.mapv(f64::from),
        (ImageArray::F64(array), "float64") => array.clone(),
        (_, dtype) => panic!("{what} is not {dtype}"),
    };
    assert_eq!(values.dim(), (plane.values.len(), plane.values[0].len()));
    let tolerance = plane.zscale_max.map(|m| m * LOSSY_TOLERANCE_STEPS);
    for ((y, x), &got) in values.indexed_iter() {
        let want = plane.values[y][x];
        let at = format!("{what}[{y}][{x}]");
        match tolerance {
            Some(tolerance) if !plane.lossless_tiles.iter().any(|t| t.contains(y, x)) => {
                assert_quantized_close(got, want, tolerance, &at)
            }
            _ => assert_bits_eq(got, want, &at),
        }
    }
}

/// Check every aspect of `mi` against `reference`.
///
/// `expected_version` is the data-model version the file is expected to declare.
pub fn check_against_reference(mi: &MaskedImage, reference: &Reference, expected_version: &str) {
    let name = &reference.fits;
    assert_eq!(mi.data_model().name, reference.data_model.name, "{name}");
    assert_eq!(mi.data_model().version, expected_version, "{name}");

    let bbox = &reference.bbox;
    let expected = [[bbox.y.start, bbox.y.stop], [bbox.x.start, bbox.x.stop]];
    for (what, got) in [
        ("image", mi.image().bbox()),
        ("mask", mi.mask().bbox()),
        ("variance", mi.variance().bbox()),
    ] {
        let start = got.start();
        let shape = got.shape();
        let got = [
            [start[0], start[0] + shape[0] as i64],
            [start[1], start[1] + shape[1] as i64],
        ];
        assert_eq!(got, expected, "{name} {what} bbox");
    }

    check_plane(mi.image(), &reference.image, &format!("{name} image"));
    check_plane(
        mi.variance(),
        &reference.variance,
        &format!("{name} variance"),
    );

    let planes = mi.mask().planes();
    assert_eq!(planes.len(), reference.mask.planes.len(), "{name} planes");
    for (got, want) in planes.iter().zip(&reference.mask.planes) {
        match (got, want) {
            (None, None) => {}
            (Some(got), Some(want)) => {
                assert_eq!(got.name, want.name, "{name} plane name");
                assert_eq!(
                    got.description, want.description,
                    "{name} plane description"
                );
            }
            _ => panic!("{name}: plane presence differs"),
        }
    }
    for want in reference.mask.planes.iter().flatten() {
        let got = mi
            .mask()
            .get(&want.name)
            .unwrap_or_else(|| panic!("{name}: no plane {}", want.name));
        let bits = &reference.mask.bits[&want.name];
        assert_eq!(got.dim(), (bits.len(), bits[0].len()));
        for ((y, x), &value) in got.indexed_iter() {
            assert_eq!(
                u8::from(value),
                bits[y][x],
                "{name} mask {}[{y}][{x}]",
                want.name
            );
        }
    }

    match (mi.sky_projection(), &reference.sky) {
        (None, None) => {}
        (Some(projection), Some(sky)) => {
            let (ra, dec) = projection.pixel_to_sky(&sky.x, &sky.y).unwrap();
            for i in 0..sky.x.len() {
                assert_angles_close(ra[i], dec[i], sky.ra[i], sky.dec[i], MAS);
            }
            let (x, y) = projection.sky_to_pixel(&sky.ra, &sky.dec).unwrap();
            for i in 0..sky.x.len() {
                assert!(
                    (x[i] - sky.x[i]).abs() <= PIXEL_TOLERANCE
                        && (y[i] - sky.y[i]).abs() <= PIXEL_TOLERANCE,
                    "{name}: sky_to_pixel point {i}: ({}, {}) vs ({}, {})",
                    x[i],
                    y[i],
                    sky.x[i],
                    sky.y[i]
                );
            }
        }
        (got, want) => panic!(
            "{name}: sky projection present {} but reference present {}",
            got.is_some(),
            want.is_some()
        ),
    }
}
