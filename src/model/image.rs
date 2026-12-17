//! Model of the `image` schema.

use serde::{Deserialize, Serialize};

use super::array::ArrayData;
use super::transform::SkyProjectionModel;
use super::{Opaque, one};

/// An image array with its origin in the parent pixel grid.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, serde(deny_unknown_fields))]
pub struct ImageModel {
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
    /// Pixel values.
    pub data: ArrayData,
    /// Pixel position `(y, x)` of the first array element.
    pub yx0: [i64; 2],
    /// Sky projection attached to the image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky_projection: Option<SkyProjectionModel>,
    /// URL of the schema that describes this tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_url: Option<String>,
}
