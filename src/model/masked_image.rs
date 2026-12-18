//! Model of the `masked_image` schema and the trait other products share.

use serde::{Deserialize, Serialize};

use super::image::ImageModel;
use super::mask::MaskModel;
use super::transform::SkyProjectionModel;
use super::{Opaque, one};

/// The masked-image core: image, mask and variance.
///
/// Reading another product's tree with this type ignores the product's other keys.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct MaskedImageModel {
    /// Version of this schema that wrote the tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_version: Option<String>,
    /// Smallest reader major version that can interpret the tree.
    #[serde(default = "one")]
    pub min_read_version: u64,
    /// Additional unstructured metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Opaque>,
    /// Information about the butler dataset backing the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub butler_info: Option<Opaque>,
    /// Nested objects that may be saved or read more than once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indirect: Option<Opaque>,
    /// The image plane.
    pub image: ImageModel,
    /// The mask plane.
    pub mask: MaskModel,
    /// The variance plane.
    pub variance: ImageModel,
    /// Sky projection shared by the planes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky_projection: Option<SkyProjectionModel>,
    /// URL of the schema that describes this tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_url: Option<String>,
}

/// What the crate needs from the tree model of any product with a masked-image core.
pub trait MaskedImageTree {
    /// URL of the schema that describes the tree.
    fn schema_url(&self) -> Option<&str>;
    /// Version of the product's schema that wrote the tree, which every archive tree records.
    fn schema_version(&self) -> Option<&str>;
    /// Smallest reader major version that can interpret the tree.
    fn min_read_version(&self) -> u64;
    /// Additional unstructured metadata of the product.
    fn metadata(&self) -> Option<&Opaque>;
    /// Information about the butler dataset backing the file.
    fn butler_info(&self) -> Option<&Opaque>;
    /// The image plane.
    fn image(&self) -> &ImageModel;
    /// The mask plane.
    fn mask(&self) -> &MaskModel;
    /// The variance plane.
    fn variance(&self) -> &ImageModel;
    /// Sky projection shared by the planes.
    fn sky_projection(&self) -> Option<&SkyProjectionModel>;
}

impl MaskedImageTree for MaskedImageModel {
    fn schema_url(&self) -> Option<&str> {
        self.schema_url.as_deref()
    }

    fn schema_version(&self) -> Option<&str> {
        self.schema_version.as_deref()
    }

    fn min_read_version(&self) -> u64 {
        self.min_read_version
    }

    fn metadata(&self) -> Option<&Opaque> {
        self.metadata.as_ref()
    }

    fn butler_info(&self) -> Option<&Opaque> {
        self.butler_info.as_ref()
    }

    fn image(&self) -> &ImageModel {
        &self.image
    }

    fn mask(&self) -> &MaskModel {
        &self.mask
    }

    fn variance(&self) -> &ImageModel {
        &self.variance
    }

    fn sky_projection(&self) -> Option<&SkyProjectionModel> {
        self.sky_projection.as_ref()
    }
}
