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

/// Quote `text` as Python's `repr` quotes a string, for messages that Python builds with `!r`.
///
/// The quote is `'` unless the text holds `'` and no `"`.
/// Backslashes, the quote, ASCII control characters and DEL are escaped as Python escapes them.
/// A non-ASCII character is escaped when it is a control or white-space character; Python
/// also escapes format, private-use and unassigned characters, which are kept here.
pub(crate) fn py_repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(text.len() + 2);
    out.push(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_ascii() && (c < ' ' || c == '\x7f') => {
                out.push_str(&format!("\\x{:02x}", u32::from(c)));
            }
            c if !c.is_ascii() && (c.is_control() || c.is_whitespace()) => {
                let code = u32::from(c);
                if code <= 0xff {
                    out.push_str(&format!("\\x{code:02x}"));
                } else if code <= 0xffff {
                    out.push_str(&format!("\\u{code:04x}"));
                } else {
                    out.push_str(&format!("\\U{code:08x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

#[cfg(test)]
mod tests {
    use super::py_repr;

    #[test]
    fn py_repr_quotes_as_python_does() {
        for (text, want) in [
            ("plain", "'plain'"),
            ("vi'sit", "\"vi'sit\""),
            ("vi'si\"t", "'vi\\'si\"t'"),
            ("a\\b\tc\n\r", "'a\\\\b\\tc\\n\\r'"),
            ("\u{0}\u{1f}\u{7f}", "'\\x00\\x1f\\x7f'"),
            ("\u{a0}\u{2028}\u{85}", "'\\xa0\\u2028\\x85'"),
            ("im\u{e4}ges\u{ff0f}", "'im\u{e4}ges\u{ff0f}'"),
        ] {
            assert_eq!(py_repr(text), want, "{text:?}");
        }
    }
}
