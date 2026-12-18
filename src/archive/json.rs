//! The JSON backend: the whole file is the tree and every array is written into it.

use serde::Deserialize;

use super::{ArchiveFormat, ArchiveInfo, InputArchive, NdArray, TreeSource};
use crate::error::{Error, Result};
use crate::model::{ArrayReference, Opaque, PointerModel, parse_tree};

/// The only top-level key the archive itself reads.
#[derive(Deserialize)]
struct SchemaStamp {
    schema_url: Option<Opaque>,
}

/// Whether Python treats `value` as true, as its `bool()` does.
fn is_truthy(value: &Opaque) -> bool {
    match value {
        Opaque::Null => false,
        Opaque::Bool(b) => *b,
        Opaque::Int(i) => *i != 0,
        Opaque::UInt(u) => *u != 0,
        Opaque::Float(f) => *f != 0.0,
        Opaque::String(s) => !s.is_empty(),
        Opaque::Array(a) => !a.is_empty(),
        Opaque::Object(o) => !o.is_empty(),
    }
}

/// A JSON document read as an archive.
pub(crate) struct JsonArchive<'a> {
    text: &'a str,
    info: ArchiveInfo,
}

impl<'a> JsonArchive<'a> {
    /// Open a JSON document, which must be UTF-8 and carry a top-level `schema_url`.
    ///
    /// As in Python's JSON backend, a `schema_url` that Python treats as false is missing,
    /// the URL must pass [`ArchiveInfo::from_schema_url`], and there is no format version.
    pub(crate) fn open(bytes: &'a [u8]) -> Result<Self> {
        let text = std::str::from_utf8(bytes)
            .map_err(|e| Error::Invalid(format!("JSON archive is not UTF-8: {e}")))?;
        let stamp: SchemaStamp = parse_tree(text)?;
        let url = match stamp.schema_url {
            Some(Opaque::String(url)) if !url.is_empty() => url,
            Some(value) if is_truthy(&value) => {
                return Err(Error::Invalid(format!(
                    "the top-level schema_url is not a string: {value:?}"
                )));
            }
            _ => {
                return Err(Error::Invalid(
                    "The JSON archive has no schema_url in its top-level JSON tree.".into(),
                ));
            }
        };
        Ok(JsonArchive {
            text,
            info: ArchiveInfo::from_schema_url(ArchiveFormat::Json, &url, None)?,
        })
    }
}

impl InputArchive for JsonArchive<'_> {
    fn info(&self) -> &ArchiveInfo {
        &self.info
    }

    fn tree(&self) -> Result<TreeSource> {
        Ok(TreeSource::Json(self.text.to_owned()))
    }

    fn pointer(&self, pointer: &PointerModel) -> Result<TreeSource> {
        match pointer {
            PointerModel::Json { .. } => Err(Error::Unsupported("JSON archive pointers".into())),
            _ => Err(Error::Invalid(
                "a JSON archive cannot resolve a pointer of another archive format".into(),
            )),
        }
    }

    /// Refuse a referenced array, as Python's JSON backend does.
    fn read_array(&self, _reference: &ArrayReference) -> Result<NdArray> {
        Err(Error::Invalid(
            "Only inline arrays are supported in JSON archives.".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::ArchiveFormat;
    use crate::model::{ArraySource, NumberType};

    fn fixture() -> Vec<u8> {
        std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/json/visit_image/visit_image-1.1.0-dp2.json"
        ))
        .unwrap()
    }

    #[test]
    fn json_archive_info_and_tree() {
        let bytes = fixture();
        let archive = JsonArchive::open(&bytes).unwrap();
        let info = archive.info();
        assert_eq!(info.format(), ArchiveFormat::Json);
        assert_eq!(
            info.schema_url(),
            "https://images.lsst.io/schemas/visit_image-1.1.0"
        );
        assert_eq!(info.schema_name(), "visit_image");
        assert_eq!(info.schema_version(), "1.1.0");
        assert_eq!(info.format_version(), None);
        let TreeSource::Json(text) = archive.tree().unwrap();
        assert!(text.starts_with('{'));
        let opened = crate::archive::open_archive(&bytes).unwrap();
        assert_eq!(opened.info(), info);
    }

    #[test]
    fn open_rejects_bad_input() {
        assert!(matches!(
            JsonArchive::open(&[0xff, 0xfe]),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            JsonArchive::open(b"{\"a\": 1}"),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(JsonArchive::open(b"{"), Err(Error::Json(_))));
    }

    #[test]
    fn top_level_schema_url_is_checked_as_python_does() {
        let missing = "The JSON archive has no schema_url in its top-level JSON tree.";
        for value in ["null", "\"\"", "false", "0", "0.0", "[]", "{}"] {
            let text = format!(r#"{{"schema_url": {value}}}"#);
            match JsonArchive::open(text.as_bytes()) {
                Err(Error::Invalid(message)) => assert_eq!(message, missing, "{value}"),
                other => panic!("{value}: {:?}", other.map(|_| ())),
            }
        }
        for value in ["1", "true", "[1]", "NaN"] {
            let text = format!(r#"{{"schema_url": {value}}}"#);
            assert!(
                matches!(JsonArchive::open(text.as_bytes()), Err(Error::Invalid(_))),
                "{value}"
            );
        }
        let not_tadpl = br#"{"schema_url": "https://example.org/visit_image-1.1.0"}"#;
        match JsonArchive::open(not_tadpl) {
            Err(Error::Invalid(message)) => assert!(
                message.starts_with(
                    "Schema URL 'https://example.org/visit_image-1.1.0' does not have the required"
                ),
                "{message}"
            ),
            other => panic!("{:?}", other.map(|_| ())),
        }
    }

    #[test]
    fn array_reference_in_json_archive_is_invalid() {
        let bytes = fixture();
        let archive = JsonArchive::open(&bytes).unwrap();
        let reference = ArrayReference {
            source: ArraySource::Name("fits:IMAGE".into()),
            shape: vec![1, 1],
            datatype: NumberType::Float32,
            byteorder: None,
        };
        match archive.get_array(crate::model::ArrayModel::Reference(&reference)) {
            Err(Error::Invalid(message)) => {
                assert_eq!(
                    message,
                    "Only inline arrays are supported in JSON archives."
                )
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn pointers_are_unsupported_or_invalid() {
        let bytes = fixture();
        let archive = JsonArchive::open(&bytes).unwrap();
        let json = PointerModel::Json {
            reference: "#/a".into(),
        };
        assert!(matches!(archive.pointer(&json), Err(Error::Unsupported(_))));
        let fits = PointerModel::Fits {
            column: crate::model::Opaque::Null,
            row: 1,
        };
        assert!(matches!(archive.pointer(&fits), Err(Error::Invalid(_))));
    }
}
