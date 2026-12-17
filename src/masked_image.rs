//! The masked image: the entry point for reading any file whose tree has a masked-image core.

use std::io::Read;

use crate::archive::{InputArchive, open_archive};
use crate::error::{Error, Result};
use crate::geom::Bbox;
use crate::image::Image;
use crate::mask::Mask;
use crate::model::{MaskedImageModel, MaskedImageTree};
use crate::projection::SkyProjection;
use crate::version::{DataModel, check_core};

/// An image with its mask and variance, as stored by any product with a masked-image core.
///
/// Products other than `masked_image` itself open too; their extra content is ignored.
#[derive(Debug)]
pub struct MaskedImage {
    /// The image plane.
    pub image: Image,
    /// The mask plane.
    pub mask: Mask,
    /// The variance plane.
    pub variance: Image,
    /// Sky projection of the pixel grid, when the file records one.
    pub sky_projection: Option<SkyProjection>,
    /// The data model the file declares.
    pub data_model: DataModel,
}

impl MaskedImage {
    /// The part of the masked image inside `bbox`, given in the same pixel coordinates as the planes.
    ///
    /// The planes are copied.
    /// The sky projection and data model carry over unchanged because pixel coordinates are absolute.
    /// Fails with [`Error::OutOfBounds`] unless every plane's box contains `bbox`.
    pub fn subset(&self, bbox: &Bbox) -> Result<MaskedImage> {
        Ok(MaskedImage {
            image: self.image.subset(bbox)?,
            mask: self.mask.subset(bbox)?,
            variance: self.variance.subset(bbox)?,
            sky_projection: self.sky_projection.clone(),
            data_model: self.data_model.clone(),
        })
    }

    /// Read a FITS or JSON file held in memory.
    pub fn from_bytes(bytes: &[u8]) -> Result<MaskedImage> {
        let archive = open_archive(bytes)?;
        let model = archive.tree()?.parse::<MaskedImageModel>()?;
        MaskedImage::from_model(&model, &*archive)
    }

    /// Read a FITS or JSON file from `reader`, which is read to its end.
    pub fn from_reader<R: Read>(mut reader: R) -> Result<MaskedImage> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        MaskedImage::from_bytes(&bytes)
    }

    /// Read a FITS or JSON file from `path`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read(path: impl AsRef<std::path::Path>) -> Result<MaskedImage> {
        MaskedImage::from_bytes(&std::fs::read(path)?)
    }

    /// Build a masked image from a parsed tree, reading referenced arrays from `archive`.
    ///
    /// Product crates call this with their own tree model.
    /// The projection is the tree's own, or the image's when the tree has none.
    pub fn from_model(
        tree: &dyn MaskedImageTree,
        archive: &dyn InputArchive,
    ) -> Result<MaskedImage> {
        let data_model = check_core(tree)?;
        let image = Image::from_model(tree.image(), archive)?;
        let variance = Image::from_model(tree.variance(), archive)?;
        let mask = Mask::from_model(tree.mask(), archive)?;
        check_planes(&image, &mask, &variance)?;
        let sky_projection = tree
            .sky_projection()
            .or(tree.image().sky_projection.as_ref())
            .map(|model| SkyProjection::from_model(model, archive))
            .transpose()?;
        Ok(MaskedImage {
            image,
            mask,
            variance,
            sky_projection,
            data_model,
        })
    }
}

/// Check that the planes can form one masked image, as Python's `MaskedImage.__init__` does.
///
/// The three planes must share one bounding box, and the variance may carry a unit only if
/// the image does.
/// Python also requires the variance unit to be the square of the image unit; units are
/// strings here, so that check is not made.
fn check_planes(image: &Image, mask: &Mask, variance: &Image) -> Result<()> {
    if image.bbox != *mask.bbox() {
        return Err(Error::Invalid(format!(
            "Image ({}) and mask ({}) bboxes do not agree.",
            image.bbox,
            mask.bbox()
        )));
    }
    if image.bbox != variance.bbox {
        return Err(Error::Invalid(format!(
            "Image ({}) and variance ({}) bboxes do not agree.",
            image.bbox, variance.bbox
        )));
    }
    if image.unit.is_none()
        && let Some(unit) = &variance.unit
    {
        return Err(Error::Invalid(format!(
            "Image has no units but variance does ({unit})."
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::InlineOnly;
    use crate::error::Error;
    use crate::model::{ArrayData, parse_tree};

    fn fixture(relative: &str) -> MaskedImageModel {
        let path = format!("{}/tests/data/json/{relative}", env!("CARGO_MANIFEST_DIR"));
        parse_tree(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn invalid_message(tree: &MaskedImageModel) -> String {
        match MaskedImage::from_model(tree, &InlineOnly::new()) {
            Err(Error::Invalid(message)) => message,
            other => panic!("expected Error::Invalid, got {other:?}"),
        }
    }

    #[test]
    fn planes_must_share_one_bounding_box() {
        let tree = fixture("visit_image/visit_image-1.1.0-dp2.json");
        assert!(MaskedImage::from_model(&tree, &InlineOnly::new()).is_ok());

        let mut shifted_mask = tree.clone();
        shifted_mask.mask.yx0 = [1, 0];
        assert_eq!(
            invalid_message(&shifted_mask),
            "Image ([y=0:16, x=0:16]) and mask ([y=1:17, x=0:16]) bboxes do not agree."
        );

        let mut shifted_variance = tree.clone();
        shifted_variance.variance.yx0 = [0, -2];
        assert_eq!(
            invalid_message(&shifted_variance),
            "Image ([y=0:16, x=0:16]) and variance ([y=0:16, x=-2:14]) bboxes do not agree."
        );
    }

    #[test]
    fn variance_without_image_unit_is_invalid() {
        let mut tree = fixture("masked_image/masked_image-1.0.0.json");
        assert!(MaskedImage::from_model(&tree, &InlineOnly::new()).is_ok());
        let ArrayData::Inline(value) = tree.variance.data.clone() else {
            panic!("the fixture's variance has no unit");
        };
        tree.variance.data = ArrayData::InlineQuantity {
            value,
            unit: "nJy**2".into(),
        };
        assert_eq!(
            invalid_message(&tree),
            "Image has no units but variance does (nJy**2)."
        );
    }
}
