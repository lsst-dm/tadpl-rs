//! Pixel-to-sky transforms rebuilt from their stored AST mappings.

use std::f64::consts::{PI, TAU};

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::frames::{BasicFrame, BasicFrameBuilder, Frame, FrameRef, FrameSet, SkyFrame};
use starlink_ast::from_native_string;
use starlink_ast::mappings::{CmpMap, Composition, DynMapping, ShiftMap, UnitMap};

use crate::archive::InputArchive;
use crate::error::{Error, Result};
use crate::geom::Bbox;
use crate::model::{
    FrameModel, MappingModel, Opaque, PixelFrame, SkyFrameName, SkyProjectionModel, TransformModel,
};

/// The AST mappings of a stored transform with the frames and bounds they connect.
///
/// The frames, bounds and individual mappings are kept so that a writer can reproduce the stored form.
#[derive(Clone, Debug)]
pub struct Transform {
    frames: Vec<FrameModel>,
    bounds: Vec<Opaque>,
    steps: Vec<DynMapping>,
    composed: DynMapping,
}

impl Transform {
    /// Rebuild a transform from its model.
    ///
    /// With no mappings the transform is the identity.
    /// Mappings stored as pointers are not supported.
    pub fn from_model(m: &TransformModel, _archive: &dyn InputArchive) -> Result<Transform> {
        if m.frames.len() != m.bounds.len() {
            return Err(Error::Invalid(format!(
                "inconsistent lengths for 'frames' ({}) and 'bounds' ({})",
                m.frames.len(),
                m.bounds.len()
            )));
        }
        if m.frames.len() != m.mappings.len() + 1 {
            return Err(Error::Invalid(format!(
                "inconsistent lengths for 'frames' ({}) and 'mappings' ({}; should be one less)",
                m.frames.len(),
                m.mappings.len()
            )));
        }
        let steps = m
            .mappings
            .iter()
            .map(step_mapping)
            .collect::<Result<Vec<_>>>()?;
        let mut composed: DynMapping = match steps.first() {
            Some(first) => first.clone(),
            None => Box::new(UnitMap::new(2)?),
        };
        for next in steps.iter().skip(1) {
            composed = Box::new(CmpMap::new(composed, next.clone(), Composition::Series)?);
        }
        Ok(Transform {
            frames: m.frames.clone(),
            bounds: m.bounds.clone(),
            steps,
            composed,
        })
    }

    /// The frames the steps connect, one more than there are steps.
    pub fn frames(&self) -> &[FrameModel] {
        &self.frames
    }

    /// The stored bounds of each frame, uninterpreted.
    pub fn bounds(&self) -> &[Opaque] {
        &self.bounds
    }

    /// The mappings as stored, one between each pair of consecutive frames.
    pub fn steps(&self) -> &[DynMapping] {
        &self.steps
    }

    /// The steps composed in series.
    pub fn mapping(&self) -> &DynMapping {
        &self.composed
    }
}

/// Rebuild one stored mapping.
///
/// A stored `FrameSet` stays a `FrameSet`, which maps from its base to its current frame.
fn step_mapping(m: &MappingModel) -> Result<DynMapping> {
    match m {
        MappingModel::Ast(ast) => from_native_string(&ast.ast)?
            .into_mapping()
            .ok_or_else(|| Error::Ast("the stored AST object is not a mapping".into())),
        MappingModel::Pointer(_) => Err(Error::Unsupported("archive pointer mappings".into())),
    }
}

/// A transform from pixel coordinates to ICRS sky coordinates.
#[derive(Clone, Debug)]
pub struct SkyProjection {
    pixel_to_sky: Transform,
    fits_approximation: Option<Transform>,
    in_frame: PixelFrame,
}

impl SkyProjection {
    /// Rebuild a projection from its model.
    pub fn from_model(m: &SkyProjectionModel, archive: &dyn InputArchive) -> Result<SkyProjection> {
        let pixel_to_sky = Transform::from_model(&m.pixel_to_sky, archive)?;
        let fits_approximation = m
            .fits_approximation
            .as_ref()
            .map(|t| Transform::from_model(t, archive))
            .transpose()?;
        let Some(FrameModel::Pixel(in_frame)) = pixel_to_sky.frames.first() else {
            return Err(Error::NotAMaskedImage(
                "the transform does not start in a pixel frame".into(),
            ));
        };
        if !is_pixel_unit(unit(in_frame)) {
            return Err(Error::NotAMaskedImage(
                "the transform is not a mapping from pixel coordinates".into(),
            ));
        }
        if pixel_to_sky.frames.last() != Some(&FrameModel::Sky(SkyFrameName::Icrs)) {
            return Err(Error::NotAMaskedImage(
                "the transform is not a mapping to ICRS".into(),
            ));
        }
        let in_frame = in_frame.clone();
        Ok(SkyProjection {
            pixel_to_sky,
            fits_approximation,
            in_frame,
        })
    }

    /// The exact transform.
    pub fn transform(&self) -> &Transform {
        &self.pixel_to_sky
    }

    /// A FITS-compatible approximation of the transform, when one is stored.
    pub fn fits_approximation(&self) -> Option<&Transform> {
        self.fits_approximation.as_ref()
    }

    /// The pixel frame the transform starts in.
    pub fn in_frame(&self) -> &PixelFrame {
        &self.in_frame
    }

    /// Convert pixel positions to sky positions in radians, with RA in `[0, 2π)`.
    ///
    /// Positions that cannot be converted come back as NaN.
    pub fn pixel_to_sky(&self, x: &[f64], y: &[f64]) -> Result<(Vec<f64>, Vec<f64>)> {
        check_lengths(x, y)?;
        let (x, y) = standardize(&self.in_frame_standardizer(), x, y);
        let (ra, dec) = self.apply(&x, &y, true)?;
        Ok(standardize(&SKY, &ra, &dec))
    }

    /// Convert sky positions in radians to pixel positions.
    ///
    /// Positions that cannot be converted come back as NaN.
    pub fn sky_to_pixel(&self, ra: &[f64], dec: &[f64]) -> Result<(Vec<f64>, Vec<f64>)> {
        check_lengths(ra, dec)?;
        let (ra, dec) = standardize(&SKY, ra, dec);
        let (x, y) = self.apply(&ra, &dec, false)?;
        Ok(standardize(&self.in_frame_standardizer(), &x, &y))
    }

    fn in_frame_standardizer(&self) -> Standardizer {
        match self.in_frame {
            PixelFrame::FieldAngle { .. } => SYMMETRIC,
            _ => IDENTITY,
        }
    }

    /// Apply the composed mapping, turning AST's bad-value marker into NaN.
    fn apply(&self, a: &[f64], b: &[f64], forward: bool) -> Result<(Vec<f64>, Vec<f64>)> {
        if a.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let (p, q) = self.pixel_to_sky.mapping().tran2(a, b, forward)?;
        let nan = |v: Vec<f64>| -> Vec<f64> {
            v.into_iter()
                .map(|v| if v == BAD_VALUE { f64::NAN } else { v })
                .collect()
        };
        Ok((nan(p), nan(q)))
    }

    /// Build an AST `FrameSet` for viewers such as Aladin Lite and Firefly.
    ///
    /// The frames are the pixel frame, the ICRS sky frame (current) and a `GRID` frame (base)
    /// in which the first pixel of `bbox` is at `(1, 1)`.
    pub fn grid_frame_set(&self, bbox: &Bbox) -> Result<FrameSet> {
        let [y0, x0] = bbox.start();
        let mut fs = FrameSet::new(Box::new(pixel_ast_frame(&self.in_frame)?));
        fs.add_frame(
            FrameRef::Base,
            self.pixel_to_sky.mapping().clone(),
            Box::new(SkyFrame::unset_system()),
        )?;
        let sky_index = fs.current_index();
        let mut grid = BasicFrameBuilder::new(2).build()?;
        grid.set_domain("GRID");
        let shift = ShiftMap::new(vec![1.0 - x0 as f64, 1.0 - y0 as f64])?;
        fs.add_frame(FrameRef::Base, Box::new(shift), Box::new(grid))?;
        fs.set_base(FrameRef::Current)?;
        fs.set_current(FrameRef::Index(sky_index))?;
        Ok(fs)
    }
}

fn check_lengths(a: &[f64], b: &[f64]) -> Result<()> {
    if a.len() == b.len() {
        Ok(())
    } else {
        Err(Error::Invalid(format!(
            "coordinate arrays have different lengths ({} and {})",
            a.len(),
            b.len()
        )))
    }
}

/// How a frame brings each coordinate into its standard range.
type Standardizer = (fn(f64) -> f64, fn(f64) -> f64);

const IDENTITY: Standardizer = (|a| a, |a| a);
const SYMMETRIC: Standardizer = (wrap_symmetric, wrap_symmetric);
/// Longitude in `[0, 2π)` and latitude in `[-π, π)`.
const SKY: Standardizer = (wrap_positive, wrap_symmetric);

fn wrap_positive(a: f64) -> f64 {
    a.rem_euclid(TAU)
}

fn wrap_symmetric(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}

fn standardize(frame: &Standardizer, a: &[f64], b: &[f64]) -> (Vec<f64>, Vec<f64>) {
    (
        a.iter().map(|&v| (frame.0)(v)).collect(),
        b.iter().map(|&v| (frame.1)(v)).collect(),
    )
}

/// Whether astropy parses the unit string as the pixel unit.
fn is_pixel_unit(unit: &str) -> bool {
    matches!(unit, "pix" | "pixel")
}

/// The identifier AST carries for a frame.
fn ident(frame: &PixelFrame) -> String {
    let camera = |instrument: &str, visit: &Option<i64>| match visit {
        Some(v) => format!("{instrument}@{v}"),
        None => instrument.to_owned(),
    };
    match frame {
        PixelFrame::Detector {
            instrument,
            visit,
            detector,
            ..
        } => format!("{}/DETECTOR_{detector:03}", camera(instrument, visit)),
        PixelFrame::FocalPlane {
            instrument, visit, ..
        } => format!("{}/FOCAL_PLANE", camera(instrument, visit)),
        PixelFrame::FieldAngle {
            instrument, visit, ..
        } => format!("{}/FIELD_ANGLE", camera(instrument, visit)),
        PixelFrame::Tract { skymap, tract, .. } => format!("{skymap}@{tract}"),
        PixelFrame::General { .. } => "GENERAL".to_owned(),
    }
}

/// The unit of a frame's coordinates.
fn unit(frame: &PixelFrame) -> &str {
    match frame {
        PixelFrame::Detector { .. } | PixelFrame::Tract { .. } => "pixel",
        PixelFrame::FieldAngle { .. } => "rad",
        PixelFrame::FocalPlane { unit, .. } | PixelFrame::General { unit } => unit,
    }
}

/// The AST frame for the pixel frame of a projection, labeled `x` and `y`, as Python's
/// `_make_ast_frame` builds it.
///
/// Python sets the FITS spelling of the frame's unit, and a projection's pixel frame always
/// has the pixel unit, whose FITS spelling is `pix`.
fn pixel_ast_frame(frame: &PixelFrame) -> Result<BasicFrame> {
    let mut f = BasicFrameBuilder::new(2).build()?;
    f.set_ident(ident(frame));
    f.set_unit(1, "pix")?;
    f.set_unit(2, "pix")?;
    f.set_label(1, "x")?;
    f.set_label(2, "y")?;
    Ok(f)
}

#[cfg(all(test, feature = "json"))]
mod tests {
    use std::f64::consts::{PI, TAU};
    use std::fs;

    use serde::Deserialize;

    use super::*;
    use crate::archive::open_archive;
    use crate::error::Error;
    use crate::image::Image;
    use crate::model::{MappingModel, MaskedImageModel, PointerModel};

    const CELL_COADD: &str = "cell_coadd/cell_coadd-1.0.0-canonical";
    const VISIT: &str = "visit_image/visit_image-1.1.0-dp2";

    #[derive(Deserialize)]
    struct Sky {
        x: Vec<f64>,
        y: Vec<f64>,
        ra: Vec<f64>,
        dec: Vec<f64>,
        x_back: Vec<f64>,
        y_back: Vec<f64>,
    }

    #[derive(Deserialize)]
    struct Reference {
        sky: Sky,
    }

    fn data(relative: &str) -> String {
        format!("{}/tests/data/{relative}", env!("CARGO_MANIFEST_DIR"))
    }

    fn load(stem: &str) -> (MaskedImageModel, Vec<u8>) {
        let bytes = fs::read(data(&format!("json/{stem}.json"))).unwrap();
        let archive = open_archive(&bytes).unwrap();
        let model: MaskedImageModel = archive.tree().unwrap().parse().unwrap();
        drop(archive);
        (model, bytes)
    }

    fn reference(stem: &str) -> Sky {
        let name = stem.rsplit('/').next().unwrap();
        let text = fs::read_to_string(data(&format!("reference/{name}.json"))).unwrap();
        crate::model::parse_tree::<Reference>(&text).unwrap().sky
    }

    fn projection(stem: &str) -> SkyProjection {
        let (model, bytes) = load(stem);
        let archive = open_archive(&bytes).unwrap();
        SkyProjection::from_model(model.sky_projection.as_ref().unwrap(), &*archive).unwrap()
    }

    fn wrap(a: f64) -> f64 {
        (a + PI).rem_euclid(TAU) - PI
    }

    fn separation_ok(ra: f64, dec: f64, ra_ref: f64, dec_ref: f64, tol: f64) -> bool {
        (dec - dec_ref).abs() < tol && (wrap(ra - ra_ref) * dec_ref.cos()).abs() < tol
    }

    fn check_forward(stem: &str) {
        let proj = projection(stem);
        let r = reference(stem);
        let (ra, dec) = proj.pixel_to_sky(&r.x, &r.y).unwrap();
        let tol = (1.0e-3_f64 / 3600.0).to_radians();
        for i in 0..r.x.len() {
            assert!(
                separation_ok(ra[i], dec[i], r.ra[i], r.dec[i], tol),
                "{stem} point {i}: ({}, {}) vs ({}, {})",
                ra[i],
                dec[i],
                r.ra[i],
                r.dec[i]
            );
        }
    }

    #[test]
    fn cell_coadd_frameset_matches_python() {
        check_forward(CELL_COADD);
    }

    #[test]
    fn visit_polymap_matches_python() {
        check_forward(VISIT);
    }

    #[test]
    fn inverse_matches_python() {
        for stem in [CELL_COADD, VISIT] {
            let proj = projection(stem);
            let r = reference(stem);
            let (x, y) = proj.sky_to_pixel(&r.ra, &r.dec).unwrap();
            for i in 0..x.len() {
                assert!((x[i] - r.x_back[i]).abs() < 0.005, "{stem} x {i}");
                assert!((y[i] - r.y_back[i]).abs() < 0.005, "{stem} y {i}");
            }
        }
    }

    #[test]
    fn ra_is_wrapped_non_negative() {
        for stem in [CELL_COADD, VISIT] {
            let proj = projection(stem);
            let r = reference(stem);
            let (ra, _) = proj.pixel_to_sky(&r.x, &r.y).unwrap();
            assert!(ra.iter().all(|&a| (0.0..TAU).contains(&a)), "{stem}");
        }
        // A point far to the west has a raw RA below zero.
        let proj = projection(CELL_COADD);
        let (ra, _) = proj.pixel_to_sky(&[-1.0e4], &[0.0]).unwrap();
        assert!((0.0..TAU).contains(&ra[0]));
        let raw = proj
            .transform()
            .mapping()
            .tran2(&[-1.0e4], &[0.0], true)
            .unwrap()
            .0[0];
        assert!(raw < 0.0, "raw RA {raw} is not negative");
    }

    #[test]
    fn mismatched_lengths_are_invalid() {
        let proj = projection(CELL_COADD);
        assert!(matches!(
            proj.pixel_to_sky(&[1.0, 2.0], &[1.0]),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            proj.sky_to_pixel(&[1.0], &[]),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn pointer_mapping_is_unsupported() {
        let (mut model, bytes) = load(CELL_COADD);
        let archive = open_archive(&bytes).unwrap();
        let sp = model.sky_projection.as_mut().unwrap();
        sp.pixel_to_sky.mappings[0] = MappingModel::Pointer(PointerModel::Json {
            reference: "#/indirect/0".into(),
        });
        assert!(matches!(
            SkyProjection::from_model(sp, &*archive),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn inconsistent_counts_are_invalid() {
        let (mut model, bytes) = load(CELL_COADD);
        let archive = open_archive(&bytes).unwrap();
        let sp = model.sky_projection.as_mut().unwrap();
        sp.pixel_to_sky.bounds.pop();
        assert!(matches!(
            SkyProjection::from_model(sp, &*archive),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn transform_keeps_its_parts() {
        let (mut model, bytes) = load(VISIT);
        let archive = open_archive(&bytes).unwrap();
        let sp = model.sky_projection.as_mut().unwrap();
        let proj = SkyProjection::from_model(sp, &*archive).unwrap();
        assert_eq!(proj.transform().frames().len(), 2);
        assert_eq!(proj.transform().bounds().len(), 2);
        assert_eq!(proj.transform().steps().len(), 1);
        assert!(proj.fits_approximation().is_none());
        assert!(matches!(
            proj.in_frame(),
            crate::model::PixelFrame::Detector { .. }
        ));
        sp.fits_approximation = Some(sp.pixel_to_sky.clone());
        let proj = SkyProjection::from_model(sp, &*archive).unwrap();
        assert!(proj.fits_approximation().is_some());
    }

    #[test]
    fn grid_frame_set_honors_origin() {
        use starlink_ast::prelude::Mapping;

        let (model, bytes) = load(CELL_COADD);
        let archive = open_archive(&bytes).unwrap();
        let proj = projection(CELL_COADD);
        let image = Image::from_model(&model.image, &*archive).unwrap();
        assert_eq!(image.bbox().start(), [48, 36]);
        let fs = proj.grid_frame_set(image.bbox()).unwrap();
        assert_eq!(fs.nframe(), 3);
        assert_eq!(fs.base().domain(), "GRID");
        let (ra, dec) = fs.tran2(&[1.0], &[1.0], true).unwrap();
        let (ra0, dec0) = proj.pixel_to_sky(&[36.0], &[48.0]).unwrap();
        assert!(wrap(ra[0] - ra0[0]).abs() < 1e-12);
        assert!((dec[0] - dec0[0]).abs() < 1e-12);
    }

    #[test]
    fn grid_frame_set_frames_match_python() {
        use starlink_ast::frames::FrameRef;
        // Frames of the FrameSet Python's `as_fits_wcs` builds for each fixture, in order:
        // (Ident, Domain, units, labels).
        let sky = (
            "",
            "SKY",
            ["hh:mm:ss.s", "ddd:mm:ss"],
            ["Right ascension", "Declination"],
        );
        let grid = ("", "GRID", ["", ""], ["Axis 1", "Axis 2"]);
        for (stem, ident) in [
            (CELL_COADD, "lsst_cells_v2@9813"),
            (VISIT, "LSSTCam@2025052300201/DETECTOR_118"),
        ] {
            let (model, bytes) = load(stem);
            let archive = open_archive(&bytes).unwrap();
            let image = Image::from_model(&model.image, &*archive).unwrap();
            let fs = projection(stem).grid_frame_set(image.bbox()).unwrap();
            assert_eq!(
                (fs.nframe(), fs.base_index(), fs.current_index()),
                (3, 3, 2),
                "{stem}"
            );
            let pixel = (ident, "", ["pix", "pix"], ["x", "y"]);
            for (index, want) in [(1, pixel), (2, sky), (3, grid)] {
                let frame = fs.frame(FrameRef::Index(index)).unwrap();
                let got = (
                    frame.ident(),
                    frame.domain(),
                    [frame.unit(1).unwrap(), frame.unit(2).unwrap()],
                    [frame.label(1).unwrap(), frame.label(2).unwrap()],
                );
                assert_eq!(
                    got,
                    (
                        want.0,
                        want.1,
                        want.2.map(String::from),
                        want.3.map(String::from)
                    ),
                    "{stem} frame {index}"
                );
            }
        }
    }

    #[test]
    fn empty_input_gives_empty_output() {
        let proj = projection(CELL_COADD);
        assert_eq!(proj.pixel_to_sky(&[], &[]).unwrap(), (vec![], vec![]));
        assert_eq!(proj.sky_to_pixel(&[], &[]).unwrap(), (vec![], vec![]));
    }

    #[test]
    fn unconvertible_points_are_nan() {
        let proj = projection(CELL_COADD);
        let r = reference(CELL_COADD);
        let (ra, dec) = proj.pixel_to_sky(&r.x[..1], &r.y[..1]).unwrap();
        let (x, y) = proj.sky_to_pixel(&[ra[0] + PI], &[-dec[0]]).unwrap();
        assert!(x[0].is_nan() && y[0].is_nan(), "{x:?} {y:?}");
        let (ra, dec) = proj.pixel_to_sky(&[f64::NAN], &[0.0]).unwrap();
        assert!(ra[0].is_nan() && dec[0].is_nan());
    }

    #[test]
    fn stored_frame_set_stays_a_frame_set() {
        use starlink_ast::frames::FrameSet;
        let proj = projection(CELL_COADD);
        let step = proj.transform().steps()[0].as_ref();
        assert!(step.as_any().downcast_ref::<FrameSet>().is_some());
    }

    #[test]
    fn non_pixel_in_frame_is_not_a_masked_image() {
        let (mut model, bytes) = load(CELL_COADD);
        let archive = open_archive(&bytes).unwrap();
        let sp = model.sky_projection.as_mut().unwrap();
        sp.pixel_to_sky.frames[0] = FrameModel::Pixel(PixelFrame::FocalPlane {
            instrument: "X".into(),
            visit: None,
            unit: "mm".into(),
        });
        assert!(matches!(
            SkyProjection::from_model(sp, &*archive),
            Err(Error::NotAMaskedImage(_))
        ));
        sp.pixel_to_sky.frames[0] = FrameModel::Pixel(PixelFrame::General { unit: "pix".into() });
        assert!(SkyProjection::from_model(sp, &*archive).is_ok());
    }

    #[test]
    fn non_sky_out_frame_is_not_a_masked_image() {
        let (mut model, bytes) = load(CELL_COADD);
        let archive = open_archive(&bytes).unwrap();
        let sp = model.sky_projection.as_mut().unwrap();
        let last = sp.pixel_to_sky.frames.len() - 1;
        sp.pixel_to_sky.frames[last] =
            FrameModel::Pixel(PixelFrame::General { unit: "pix".into() });
        assert!(matches!(
            SkyProjection::from_model(sp, &*archive),
            Err(Error::NotAMaskedImage(_))
        ));
    }

    #[test]
    fn no_mappings_is_an_identity_transform_but_not_a_projection() {
        let (mut model, bytes) = load(CELL_COADD);
        let archive = open_archive(&bytes).unwrap();
        let sp = model.sky_projection.as_mut().unwrap();
        let t = &mut sp.pixel_to_sky;
        t.frames.truncate(1);
        t.bounds.truncate(1);
        t.mappings.clear();
        let identity = Transform::from_model(t, &*archive).unwrap();
        let (a, b) = identity.mapping().tran2(&[1.5], &[2.5], true).unwrap();
        assert_eq!((a[0], b[0]), (1.5, 2.5));
        assert!(matches!(
            SkyProjection::from_model(sp, &*archive),
            Err(Error::NotAMaskedImage(_))
        ));
    }
}
