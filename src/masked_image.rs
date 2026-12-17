//! The masked image: the entry point for reading any file whose tree has a masked-image core.

use std::io::Read;

use crate::archive::{InputArchive, open_archive};
use crate::error::Result;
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
    /// Fails with [`Error::OutOfBounds`](crate::Error::OutOfBounds) unless every plane's box contains `bbox`.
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
