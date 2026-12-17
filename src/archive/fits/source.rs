//! The `source` strings that name a FITS array, parsed with Python's grammar on ASCII input.
//!
//! Python's `tadpl` matches the whole string against
//! `fits:(?P<extname>[\w/\-]+)(,(?P<extver>\d+))?(\[\d+\])?`
//! (`FITS_SOURCE_REGEX` and `ExtensionKey.from_str` in `tadpl/fits/_common.py`).
//! `\w` and `\d` are Unicode classes there.
//! This port uses ASCII classes: `\w` is an ASCII letter, an ASCII digit or `_`, and `\d` is an
//! ASCII digit.
//! FITS header values are ASCII, so an `EXTNAME` with a non-ASCII character cannot name an HDU.
//!
//! The one outcome that differs from Python is a non-ASCII decimal digit in `EXTVER` or in
//! `[n]`.
//! Python opens `fits:IMAGE,٣` as version 3, and this port refuses it.
//!
//! Whether source strings may hold Unicode is an open question, because the JSON tree allows
//! Unicode and an HDF5 backend may too.
//! It is tracked in `docs/upstream-issues.md`, under "tadpl: the FITS source grammar uses
//! Unicode character classes".

use crate::error::{Error, Result, py_repr};

/// Parse `fits:<extname>[,<extver>][[n]]` into an extension name and version, as Python's
/// `ExtensionKey.from_str` does.
///
/// `EXTVER` defaults to 1 and the trailing `[n]` is ignored.
/// Any other form is [`Error::Invalid`] with Python's message.
pub(crate) fn parse_source(source: &str) -> Result<(String, i64)> {
    let bad = || {
        Error::Invalid(format!(
            "Bad 'source' string for FITS: {}.",
            py_repr(source)
        ))
    };
    let rest = source.strip_prefix("fits:").ok_or_else(bad)?;
    let name_end = rest
        .find(|c: char| !(is_word(c) || c == '/' || c == '-'))
        .unwrap_or(rest.len());
    let (extname, mut rest) = rest.split_at(name_end);
    if extname.is_empty() {
        return Err(bad());
    }
    let mut digits = None;
    if let Some(after) = rest.strip_prefix(',') {
        let (run, after) = split_digits(after);
        if run.is_empty() {
            return Err(bad());
        }
        digits = Some(run);
        rest = after;
    }
    if let Some(after) = rest.strip_prefix('[') {
        let (run, after) = split_digits(after);
        if run.is_empty() || after != "]" {
            return Err(bad());
        }
        rest = "";
    }
    if !rest.is_empty() {
        return Err(bad());
    }
    let extver = match digits {
        None => 1,
        Some(run) => run
            .chars()
            .try_fold(0i64, |value, c| {
                value
                    .checked_mul(10)?
                    .checked_add(i64::from(decimal_value(c)?))
            })
            .ok_or_else(|| Error::Invalid(format!("no HDU named {extname:?} version {run}")))?,
    };
    Ok((extname.to_owned(), extver))
}

/// Split `text` after its leading run of decimal digits.
fn split_digits(text: &str) -> (&str, &str) {
    let end = text
        .find(|c: char| decimal_value(c).is_none())
        .unwrap_or(text.len());
    text.split_at(end)
}

/// Whether `c` is an ASCII letter, an ASCII digit or `_`.
fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The value of `c` if it is an ASCII decimal digit.
fn decimal_value(c: char) -> Option<u32> {
    c.to_digit(10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_parse_as_in_python() {
        // Results of Python's `ExtensionKey.from_str` for each source.
        for (source, expected) in [
            ("fits:IMAGE", Some(("IMAGE", 1))),
            (
                "fits:PSF/PIFF/INTERP/SOLUTION[1]",
                Some(("PSF/PIFF/INTERP/SOLUTION", 1)),
            ),
            ("fits:MASK,2", Some(("MASK", 2))),
            ("fits:MASK,2[3]", Some(("MASK", 2))),
            ("fits:A-B_C/d9", Some(("A-B_C/d9", 1))),
            ("fits:IMAGE,0", Some(("IMAGE", 0))),
            ("fits:IMAGE,007", Some(("IMAGE", 7))),
            ("fits:IMAGE, 2", None),
            ("fits:", None),
            ("fits:IMA GE", None),
            ("fits:IMAGE[x]", None),
            ("fits:IMAGE,2,3", None),
            ("fits:IMAGE[1][2]", None),
            ("fits:A,+2", None),
            ("fits:A,-1", None),
            ("fits:IMAGE[1],2", None),
            ("hdf5:IMAGE", None),
            ("fits:IMAGE[]", None),
            ("fits:IMAGE,", None),
            ("FITS:IMAGE", None),
            ("fits:I'MAGE", None),
            // Python accepts each of these because its `\w` and `\d` are Unicode classes.
            ("fits:IMAGE,\u{663}", None),
            ("fits:IMAGE[\u{661}]", None),
            ("fits:\u{e9}t\u{e9}", None),
            ("fits:IM\u{c0}GE", None),
            ("fits:IMAGE,\u{ff12}", None),
            ("fits:IMAGE,1\u{663}", None),
        ] {
            match (parse_source(source), expected) {
                (Ok((name, ver)), Some((want_name, want_ver))) => {
                    assert_eq!((name.as_str(), ver), (want_name, want_ver), "{source:?}")
                }
                (Err(Error::Invalid(message)), None) => assert_eq!(
                    message,
                    format!("Bad 'source' string for FITS: {}.", py_repr(source))
                ),
                (other, _) => panic!("{source:?}: {other:?}"),
            }
        }
        assert_eq!(
            parse_source("fits:I'MAGE").unwrap_err().to_string(),
            Error::Invalid("Bad 'source' string for FITS: \"fits:I'MAGE\".".into()).to_string()
        );
    }

    #[test]
    fn an_extver_beyond_i64_names_no_hdu() {
        assert!(matches!(
            parse_source("fits:IMAGE,99999999999999999999"),
            Err(Error::Invalid(message)) if message == "no HDU named \"IMAGE\" version 99999999999999999999"
        ));
    }

    #[test]
    fn character_classes_are_ascii() {
        for (c, word, digit) in [
            ('_', true, false),
            ('a', true, false),
            ('Z', true, false),
            ('0', true, true),
            ('9', true, true),
            ('\u{e9}', false, false),
            ('\u{663}', false, false),
            ('\u{ff10}', false, false),
            ('\u{1d7ce}', false, false),
            ('-', false, false),
            ('/', false, false),
        ] {
            assert_eq!(is_word(c), word, "{c:?}");
            assert_eq!(decimal_value(c).is_some(), digit, "{c:?}");
        }
        assert_eq!(decimal_value('7'), Some(7));
    }
}
