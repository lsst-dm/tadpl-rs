//! Model of the `mask` schema.

use serde::{Deserialize, Serialize};

use super::array::{NumberType, PlainArray};
use super::transform::SkyProjectionModel;
use super::{Opaque, one};

/// Name and description of one mask plane.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(test, serde(deny_unknown_fields))]
pub struct MaskPlaneModel {
    /// Plane name.
    pub name: String,
    /// Human-readable description.
    pub description: String,
}

/// A bit mask stored as one or more integer arrays.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, serde(deny_unknown_fields))]
pub struct MaskModel {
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
    /// The mask arrays, each holding a slice of the bits.
    pub data: Vec<PlainArray>,
    /// Pixel position `(y, x)` of the first array element.
    pub yx0: [i64; 2],
    /// Plane descriptions in bit order; unused bits are `None`.
    pub planes: Vec<Option<MaskPlaneModel>>,
    /// Element type of the in-memory mask.
    pub dtype: NumberType,
    /// Sky projection attached to the mask.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky_projection: Option<SkyProjectionModel>,
    /// URL of the schema that describes this tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_url: Option<String>,
}
