//! Pixel-to-sky transforms rebuilt from their stored AST mappings.

use std::f64::consts::TAU;

use starlink_ast::frames::{
    BasicFrame, BasicFrameBuilder, Frame, FrameRef, FrameSet, SkyFrame, SkySystem,
};
use starlink_ast::mappings::{CmpMap, Composition, DynMapping, ShiftMap};
use starlink_ast::{AnyObject, from_native_string};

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
    /// The first frame must be a pixel frame and the last the ICRS sky frame.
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
        if !matches!(m.frames.first(), Some(FrameModel::Pixel(_))) {
            return Err(Error::NotAMaskedImage(
                "the transform does not start in a pixel frame".into(),
            ));
        }
        if !matches!(m.frames.last(), Some(FrameModel::Sky(SkyFrameName::Icrs))) {
            return Err(Error::NotAMaskedImage(
                "the transform does not end in the ICRS sky frame".into(),
            ));
        }
        if m.mappings.is_empty() {
            return Err(Error::NotAMaskedImage(
                "the transform has no mappings".into(),
            ));
        }
        let steps = m
            .mappings
            .iter()
            .map(step_mapping)
            .collect::<Result<Vec<_>>>()?;
        let mut composed = steps[0].clone();
        for next in &steps[1..] {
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
/// A stored `FrameSet` stands for its mapping from the base to the current frame.
fn step_mapping(m: &MappingModel) -> Result<DynMapping> {
    match m {
        MappingModel::Ast(ast) => match from_native_string(&ast.ast)? {
            AnyObject::FrameSet(fs) => Ok(fs.mapping(FrameRef::Base, FrameRef::Current)?),
            other => other
                .into_mapping()
                .ok_or_else(|| Error::Ast("the stored AST object is not a mapping".into())),
        },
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
    pub fn pixel_to_sky(&self, x: &[f64], y: &[f64]) -> Result<(Vec<f64>, Vec<f64>)> {
        check_lengths(x, y)?;
        let (ra, dec) = self.pixel_to_sky.mapping().tran2(x, y, true)?;
        Ok((ra.into_iter().map(|a| a.rem_euclid(TAU)).collect(), dec))
    }

    /// Convert sky positions in radians to pixel positions.
    pub fn sky_to_pixel(&self, ra: &[f64], dec: &[f64]) -> Result<(Vec<f64>, Vec<f64>)> {
        check_lengths(ra, dec)?;
        Ok(self.pixel_to_sky.mapping().tran2(ra, dec, false)?)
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
            Box::new(SkyFrame::new(SkySystem::Icrs)),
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

/// A two-axis AST frame labeled `x` and `y` for a pixel-like frame.
fn pixel_ast_frame(frame: &PixelFrame) -> Result<BasicFrame> {
    let mut f = BasicFrameBuilder::new(2).build()?;
    f.set_ident(ident(frame));
    f.set_unit(1, unit(frame))?;
    f.set_unit(2, unit(frame))?;
    f.set_label(1, "x")?;
    f.set_label(2, "y")?;
    Ok(f)
}

#[cfg(test)]
mod tests {
    use std::f64::consts::{PI, TAU};
    use std::fs;

    use serde::Deserialize;

    use super::*;
    use crate::archive::open_archive;
    use crate::error::Error;
    use crate::geom::Bbox;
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
        json5::from_str::<Reference>(&text).unwrap().sky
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
        assert_eq!(image.bbox.start(), [48, 36]);
        let fs = proj.grid_frame_set(&image.bbox).unwrap();
        assert_eq!(fs.nframe(), 3);
        assert_eq!(fs.base().domain(), "GRID");
        let (ra, dec) = fs.tran2(&[1.0], &[1.0], true).unwrap();
        let (ra0, dec0) = proj.pixel_to_sky(&[36.0], &[48.0]).unwrap();
        assert!(wrap(ra[0] - ra0[0]).abs() < 1e-12);
        assert!((dec[0] - dec0[0]).abs() < 1e-12);
        let _: &Bbox = &image.bbox;
    }
}
