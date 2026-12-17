//! Models of the `transform` and `sky_projection` schemas.

use serde::{Deserialize, Serialize};

use super::{Opaque, one};
use crate::geom::Bbox;

/// Name of a sky coordinate frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum SkyFrameName {
    /// The International Celestial Reference System.
    #[serde(rename = "ICRS")]
    Icrs,
}

/// A frame whose coordinates are pixel-like positions.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(test, serde(deny_unknown_fields))]
#[serde(tag = "frame_type")]
pub enum PixelFrame {
    /// Pixels of one detector.
    #[serde(rename = "DETECTOR")]
    Detector {
        /// Instrument name.
        instrument: String,
        /// Visit identifier, when the frame belongs to one visit.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        visit: Option<i64>,
        /// Detector identifier.
        detector: i64,
        /// Pixel bounding box.
        bbox: Bbox,
    },
    /// Focal-plane coordinates.
    #[serde(rename = "FOCAL_PLANE")]
    FocalPlane {
        /// Instrument name.
        instrument: String,
        /// Visit identifier, when the frame belongs to one visit.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        visit: Option<i64>,
        /// Unit of the coordinates.
        unit: String,
    },
    /// Field-angle coordinates.
    #[serde(rename = "FIELD_ANGLE")]
    FieldAngle {
        /// Instrument name.
        instrument: String,
        /// Visit identifier, when the frame belongs to one visit.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        visit: Option<i64>,
    },
    /// Pixels of a sky-map tract.
    #[serde(rename = "TRACT")]
    Tract {
        /// Sky-map name.
        skymap: String,
        /// Tract identifier.
        tract: i64,
        /// Pixel bounding box.
        bbox: Bbox,
    },
    /// A general frame with a single unit.
    #[serde(rename = "GENERAL")]
    General {
        /// Unit of the coordinates.
        unit: String,
    },
}

/// Either end of a transform: a sky frame or a pixel-like frame.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum FrameModel {
    /// Sky coordinates.
    Sky(SkyFrameName),
    /// Pixel-like coordinates.
    Pixel(PixelFrame),
}

/// A mapping written as AST text.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(test, serde(deny_unknown_fields))]
pub struct AstMapping {
    /// The AST dump of the mapping.
    pub ast: String,
}

/// A pointer to a serialized object stored elsewhere in the archive.
///
/// There is one variant per archive's pointer model; their key sets are disjoint.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[non_exhaustive]
#[serde(untagged)]
pub enum PointerModel {
    /// A row of a FITS binary table.
    Fits {
        /// The table column, kept uninterpreted until tables are modeled.
        column: Opaque,
        /// Row index.
        row: usize,
    },
    /// A JSON pointer into the tree.
    Json {
        /// The pointer text.
        #[serde(rename = "$ref")]
        reference: String,
    },
    /// A path within an NDF file.
    Ndf {
        /// The path.
        path: String,
    },
}

/// A mapping given either inline or by pointer.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum MappingModel {
    /// AST text.
    Ast(AstMapping),
    /// Pointer to a stored mapping.
    Pointer(PointerModel),
}

/// A chain of mappings between frames.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, serde(deny_unknown_fields))]
pub struct TransformModel {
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
    /// The frames the mappings connect.
    #[serde(default)]
    pub frames: Vec<FrameModel>,
    /// Bounds of each frame: a box or null, kept uninterpreted.
    #[serde(default)]
    pub bounds: Vec<Opaque>,
    /// The mappings.
    #[serde(default)]
    pub mappings: Vec<MappingModel>,
    /// URL of the schema that describes this tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_url: Option<String>,
}

/// Transform from pixel to sky coordinates.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, serde(deny_unknown_fields))]
pub struct SkyProjectionModel {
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
    /// The exact transform.
    pub pixel_to_sky: TransformModel,
    /// A FITS-compatible approximation of the transform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fits_approximation: Option<TransformModel>,
    /// URL of the schema that describes this tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_url: Option<String>,
}
