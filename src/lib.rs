//! Read-only reader for image files written by the Python `tadpl` package.

pub mod error;
pub mod geom;

pub use error::{Error, Result};
pub use geom::{Bbox, Interval};
