//! The masked image: the entry point for reading any file whose tree has a masked-image core.

use std::io::Read;

use crate::archive::{InputArchive, open_archive};
use crate::error::{Error, Result};
use crate::geom::Bbox;
use crate::image::Image;
use crate::mask::Mask;
use crate::model::{MaskedImageModel, MaskedImageTree, Opaque};
use crate::projection::SkyProjection;
use crate::units;
use crate::version::{DataModel, check_core};

/// An image with its mask and variance, as stored by any product with a masked-image core.
///
/// Products other than `masked_image` itself open too; their extra content is ignored.
/// The planes always share one bounding box.
#[derive(Debug)]
pub struct MaskedImage {
    image: Image,
    mask: Mask,
    variance: Image,
    sky_projection: Option<SkyProjection>,
    data_model: DataModel,
    metadata: Option<Opaque>,
    butler_info: Option<Opaque>,
}

impl MaskedImage {
    /// Assemble a masked image from its planes.
    ///
    /// The result has no butler information, which only a file supplies.
    /// Fails with [`Error::Invalid`] unless the three planes share one bounding box, as
    /// Python's `MaskedImage.__init__` does, and unless the variance unit follows the image unit.
    /// A variance without a unit gets the square of the image unit as AST writes it,
    /// and a variance with a unit must be exactly that square; a unit AST cannot parse is invalid.
    pub fn new(
        image: Image,
        mask: Mask,
        variance: Image,
        sky_projection: Option<SkyProjection>,
        metadata: Option<Opaque>,
        data_model: DataModel,
    ) -> Result<MaskedImage> {
        let variance = check_planes(&image, &mask, variance)?;
        Ok(MaskedImage {
            image,
            mask,
            variance,
            sky_projection,
            data_model,
            metadata,
            butler_info: None,
        })
    }

    /// The image plane.
    pub fn image(&self) -> &Image {
        &self.image
    }

    /// The mask plane.
    pub fn mask(&self) -> &Mask {
        &self.mask
    }

    /// The variance plane.
    pub fn variance(&self) -> &Image {
        &self.variance
    }

    /// Sky projection of the pixel grid, when the file records one.
    pub fn sky_projection(&self) -> Option<&SkyProjection> {
        self.sky_projection.as_ref()
    }

    /// The data model the file declares.
    pub fn data_model(&self) -> &DataModel {
        &self.data_model
    }

    /// The bounding box shared by the three planes.
    pub fn bbox(&self) -> &Bbox {
        self.image.bbox()
    }

    /// Unit of the image plane, when the file records one.
    pub fn unit(&self) -> Option<&str> {
        self.image.unit()
    }

    /// The unstructured metadata of the product's top-level node, when the file records any.
    pub fn metadata(&self) -> Option<&Opaque> {
        self.metadata.as_ref()
    }

    /// The butler dataset information of the product's top-level node, when the file records any.
    pub fn butler_info(&self) -> Option<&Opaque> {
        self.butler_info.as_ref()
    }

    /// The part of the masked image inside `bbox`, given in the same pixel coordinates as the planes.
    ///
    /// The planes are copied.
    /// The sky projection and data model carry over unchanged because pixel coordinates are absolute,
    /// and the metadata and butler information of the masked image and of each plane carry over,
    /// as Python's `MaskedImage.__getitem__` does.
    /// Fails with [`Error::OutOfBounds`] unless every plane's box contains `bbox`.
    pub fn subset(&self, bbox: &Bbox) -> Result<MaskedImage> {
        Ok(MaskedImage {
            image: self.image.subset(bbox)?,
            mask: self.mask.subset(bbox)?,
            variance: self.variance.subset(bbox)?,
            sky_projection: self.sky_projection.clone(),
            data_model: self.data_model.clone(),
            metadata: self.metadata.clone(),
            butler_info: self.butler_info.clone(),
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
    /// The tree's `metadata` and `butler_info` are kept, as Python's `_finish_deserialize` does.
    pub fn from_model(
        tree: &dyn MaskedImageTree,
        archive: &dyn InputArchive,
    ) -> Result<MaskedImage> {
        let data_model = check_core(tree)?;
        let image = Image::from_model(tree.image(), archive)?;
        let variance = Image::from_model(tree.variance(), archive)?;
        let mask = Mask::from_model(tree.mask(), archive)?;
        let sky_projection = tree
            .sky_projection()
            .or(tree.image().sky_projection.as_ref())
            .map(|model| SkyProjection::from_model(model, archive))
            .transpose()?;
        let mut masked_image = MaskedImage::new(
            image,
            mask,
            variance,
            sky_projection,
            tree.metadata().cloned(),
            data_model,
        )?;
        masked_image.butler_info = tree.butler_info().cloned();
        Ok(masked_image)
    }
}

/// Check that the planes can form one masked image, as Python's `MaskedImage.__init__` does,
/// and return the variance with its unit filled in.
///
/// The three planes must share one bounding box.
/// A variance may carry a unit only if the image does, and then the unit must be the square
/// of the image's; a variance without one gets that square.
fn check_planes(image: &Image, mask: &Mask, variance: Image) -> Result<Image> {
    if image.bbox() != mask.bbox() {
        return Err(Error::Invalid(format!(
            "Image ({}) and mask ({}) bboxes do not agree.",
            image.bbox(),
            mask.bbox()
        )));
    }
    if image.bbox() != variance.bbox() {
        return Err(Error::Invalid(format!(
            "Image ({}) and variance ({}) bboxes do not agree.",
            image.bbox(),
            variance.bbox()
        )));
    }
    match (image.unit(), variance.unit()) {
        (None, Some(unit)) => Err(Error::Invalid(format!(
            "Image has no units but variance does ({unit})."
        ))),
        (Some(image_unit), None) => Ok(variance.with_unit(units::squared(image_unit)?)),
        (Some(image_unit), Some(variance_unit)) => {
            if units::is_square_of(variance_unit, image_unit)? {
                Ok(variance)
            } else {
                Err(Error::Invalid(format!(
                    "Variance unit ({variance_unit}) should be the square of the image unit ({image_unit})."
                )))
            }
        }
        (None, None) => Ok(variance),
    }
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
    fn new_checks_the_planes() {
        let tree = fixture("visit_image/visit_image-1.1.0-dp2.json");
        let mi = MaskedImage::from_model(&tree, &InlineOnly::new()).unwrap();
        let rebuilt = MaskedImage::new(
            mi.image().clone(),
            mi.mask().clone(),
            mi.variance().clone(),
            mi.sky_projection().cloned(),
            mi.metadata().cloned(),
            mi.data_model().clone(),
        )
        .unwrap();
        assert_eq!(rebuilt.image().array(), mi.image().array());
        assert_eq!(rebuilt.bbox(), mi.bbox());
        assert_eq!(rebuilt.unit(), Some("nJy"));
        let part = Bbox::from_shape([4, 4], [0, 0]).unwrap();
        assert!(matches!(
            MaskedImage::new(
                mi.image().clone(),
                mi.mask().subset(&part).unwrap(),
                mi.variance().clone(),
                None,
                None,
                mi.data_model().clone(),
            ),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn metadata_and_butler_info_are_kept_and_subset() {
        use crate::model::Opaque;

        let mut tree = fixture("visit_image/visit_image-1.1.0-dp2.json");
        let tagged = |tag: &str| {
            Some(Opaque::Object(vec![(
                "tag".to_owned(),
                Opaque::String(tag.to_owned()),
            )]))
        };
        assert!(tree.metadata.is_some());
        tree.butler_info = tagged("product butler");
        tree.image.metadata = tagged("image metadata");
        tree.image.butler_info = tagged("image butler");
        tree.mask.metadata = tagged("mask metadata");
        tree.mask.butler_info = tagged("mask butler");
        tree.variance.metadata = tagged("variance metadata");
        let mi = MaskedImage::from_model(&tree, &InlineOnly::new()).unwrap();
        let part = Bbox::from_shape([3, 5], [2, 4]).unwrap();
        let sub = mi.subset(&part).unwrap();
        for m in [&mi, &sub] {
            assert_eq!(m.metadata(), tree.metadata.as_ref());
            assert_eq!(m.butler_info(), tree.butler_info.as_ref());
            assert_eq!(m.image().metadata(), tree.image.metadata.as_ref());
            assert_eq!(m.image().butler_info(), tree.image.butler_info.as_ref());
            assert_eq!(m.mask().metadata(), tree.mask.metadata.as_ref());
            assert_eq!(m.mask().butler_info(), tree.mask.butler_info.as_ref());
            assert_eq!(m.variance().metadata(), tree.variance.metadata.as_ref());
            assert_eq!(m.variance().butler_info(), None);
        }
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
