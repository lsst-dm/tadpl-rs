//! Error type shared by every reader in the crate.

/// Failure while reading or interpreting a file.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The FITS backend failed.
    #[error("FITS error: {0}")]
    Fits(String),
    /// JSON text could not be parsed or did not match the expected shape.
    #[error("JSON error: {0}")]
    Json(String),
    /// The AST library failed.
    #[error("AST error: {0}")]
    Ast(String),
    /// The file needs a newer reader than this one.
    #[error("{schema} needs reader major {min_read_version}; this reader supports {supported}")]
    UnsupportedVersion {
        /// Schema or product name.
        schema: String,
        /// Minimum reader major version the file requires.
        min_read_version: u64,
        /// Reader major version this crate supports.
        supported: u64,
    },
    /// The file does not hold a masked image.
    #[error("not a masked image: {0}")]
    NotAMaskedImage(String),
    /// The file uses a feature this reader does not implement.
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// The file is malformed.
    #[error("invalid file: {0}")]
    Invalid(String),
    /// A requested region is not inside the object it is taken from.
    #[error("out of bounds: {0}")]
    OutOfBounds(String),
    /// An I/O operation failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Result alias using [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

impl From<starlink_ast::error::AstError> for Error {
    fn from(e: starlink_ast::error::AstError) -> Self {
        Error::Ast(e.to_string())
    }
}
