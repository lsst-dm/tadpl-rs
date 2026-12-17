//! Read-only reader for image files written by the Python `tadpl` package.

mod alloc;
pub mod archive;
pub mod error;
pub mod geom;
pub mod image;
pub mod mask;
pub mod masked_image;
pub mod model;
pub mod projection;
mod units;
pub mod version;

pub use archive::{ArchiveFormat, ArchiveInfo, InputArchive, NdArray, TreeSource, open_archive};
pub use error::{Error, Result};
pub use geom::{Bbox, Interval};
pub use image::{Image, ImageArray};
pub use mask::{Mask, MaskArray, MaskPlane, MaskPlaneBit, MaskSchema};
pub use masked_image::MaskedImage;
pub use model::MaskedImageTree;
pub use projection::{SkyProjection, Transform};
pub use version::{DataModel, check_stamp};
