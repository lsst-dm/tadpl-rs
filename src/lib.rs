//! Read-only reader for image files written by the Python `tadpl` package.

pub mod archive;
pub mod error;
pub mod geom;
pub mod model;
pub mod version;

pub use archive::{ArchiveFormat, ArchiveInfo, InputArchive, NdArray, TreeSource, open_archive};
pub use error::{Error, Result};
pub use geom::{Bbox, Interval};
pub use model::MaskedImageTree;
pub use version::{DataModel, check_stamp};
