//! The JSON backend: the whole file is the tree and every array is written into it.

use serde::Deserialize;

use super::{ArchiveFormat, ArchiveInfo, InputArchive, NdArray, TreeSource};
use crate::error::{Error, Result};
use crate::model::{ArrayReference, PointerModel, parse_schema_url, parse_tree};

/// The only top-level key the archive itself reads.
#[derive(Deserialize)]
struct SchemaStamp {
    schema_url: Option<String>,
}

/// A JSON document read as an archive.
pub(crate) struct JsonArchive<'a> {
    text: &'a str,
    info: ArchiveInfo,
}

impl<'a> JsonArchive<'a> {
    /// Open a JSON document, which must be UTF-8 and carry a top-level `schema_url`.
    pub(crate) fn open(bytes: &'a [u8]) -> Result<Self> {
        let text = std::str::from_utf8(bytes)
            .map_err(|e| Error::Invalid(format!("JSON archive is not UTF-8: {e}")))?;
        let stamp: SchemaStamp = parse_tree(text)?;
        let url = stamp
            .schema_url
            .ok_or_else(|| Error::Invalid("JSON archive has no top-level schema_url".into()))?;
        Ok(JsonArchive {
            text,
            info: ArchiveInfo {
                format: ArchiveFormat::Json,
                schema: parse_schema_url(&url)?,
            },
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

    fn read_array(&self, _reference: &ArrayReference) -> Result<NdArray> {
        Err(Error::Invalid(
            "a JSON archive holds inline arrays only".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::ArchiveFormat;
    use crate::model::{ArraySource, NumberType, parse_schema_url};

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
        let schema = parse_schema_url("https://example.org/visit_image-1.1.0").unwrap();
        assert_eq!(
            archive.info(),
            &ArchiveInfo {
                format: ArchiveFormat::Json,
                schema
            }
        );
        let TreeSource::Json(text) = archive.tree().unwrap();
        assert!(text.starts_with('{'));
        let opened = crate::archive::open_archive(&bytes).unwrap();
        assert_eq!(opened.info().format, ArchiveFormat::Json);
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
    fn array_reference_in_json_archive_is_invalid() {
        let bytes = fixture();
        let archive = JsonArchive::open(&bytes).unwrap();
        let reference = ArrayReference {
            source: ArraySource::Name("fits:IMAGE".into()),
            shape: vec![1, 1],
            datatype: NumberType::Float32,
            byteorder: None,
        };
        assert!(matches!(
            archive.read_array(&reference),
            Err(Error::Invalid(_))
        ));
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
