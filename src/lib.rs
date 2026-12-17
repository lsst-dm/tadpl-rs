//! Read-only reader for image files written by the Python `tadpl` package.

pub mod error;
pub mod geom;
pub mod model;
pub mod version;

pub use error::{Error, Result};
pub use geom::{Bbox, Interval};
pub use model::MaskedImageTree;
pub use version::{DataModel, check_stamp};
