//! Serde models of the JSON tree that Python `tadpl` writes for a masked image.
//!
//! The types mirror the Python pydantic models field for field, in the order
//! Python writes them, so serializing a parsed tree reproduces every field.
//! Fields the crate does not interpret are held as [`Opaque`] values.

pub mod array;
pub mod image;
pub mod mask;
pub mod masked_image;
pub mod transform;

use std::fmt;

use serde::de::{self, DeserializeOwned, MapAccess, SeqAccess, Visitor};
use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub use array::{
    ArrayData, ArrayModel, ArrayReference, ArraySource, InlineArray, Nested, NumberType, PlainArray,
};
pub use image::ImageModel;
pub use mask::{MaskModel, MaskPlaneModel};
pub use masked_image::{MaskedImageModel, MaskedImageTree};
pub use transform::{
    AstMapping, FrameModel, MappingModel, PixelFrame, PointerModel, SkyFrameName,
    SkyProjectionModel, TransformModel,
};

use crate::error::{Error, Result};

/// Deepest nesting of arrays and objects that [`parse_tree`] accepts.
///
/// This is the limit of the JSON parser Python reads trees with (`pydantic_core`'s `jiter`),
/// which accepts 201 levels, counting the top-level object as the first, and refuses 202.
/// The parser and the deserializers here recurse once per level, so deeper text could
/// exhaust the stack.
pub const MAX_NESTING_DEPTH: usize = 201;

/// Parse JSON text, including the `NaN` and `Infinity` tokens Python writes.
///
/// Every tree the crate reads is parsed here.
/// Fails with [`Error::Json`] if arrays and objects nest deeper than [`MAX_NESTING_DEPTH`],
/// before any parsing starts.
pub fn parse_tree<T: DeserializeOwned>(text: &str) -> Result<T> {
    let depth = nesting_depth(text);
    if depth > MAX_NESTING_DEPTH {
        return Err(Error::Json(format!(
            "arrays and objects nest {depth} deep, beyond the limit of {MAX_NESTING_DEPTH}"
        )));
    }
    json5::from_str(text).map_err(|e| Error::Json(e.to_string()))
}

/// The deepest nesting of `[` and `{` in JSON5 text, outside strings and comments.
///
/// Strings are delimited by `"` or `'`, and a backslash in a string escapes the next character.
/// A `//` comment ends at a line terminator and a `/*` comment at `*/`.
/// Malformed text is scanned as far as it goes; the parser reports the error.
pub(crate) fn nesting_depth(text: &str) -> usize {
    enum State {
        Code,
        String { quote: char, escaped: bool },
        LineComment,
        BlockComment,
    }
    let mut state = State::Code;
    let mut depth = 0usize;
    let mut deepest = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        state = match state {
            State::Code => match c {
                '[' | '{' => {
                    depth += 1;
                    deepest = deepest.max(depth);
                    State::Code
                }
                ']' | '}' => {
                    depth = depth.saturating_sub(1);
                    State::Code
                }
                '"' | '\'' => State::String {
                    quote: c,
                    escaped: false,
                },
                '/' if chars.next_if_eq(&'/').is_some() => State::LineComment,
                '/' if chars.next_if_eq(&'*').is_some() => State::BlockComment,
                _ => State::Code,
            },
            State::String { quote, escaped } => {
                if escaped {
                    State::String {
                        quote,
                        escaped: false,
                    }
                } else if c == '\\' {
                    State::String {
                        quote,
                        escaped: true,
                    }
                } else if c == quote {
                    State::Code
                } else {
                    State::String {
                        quote,
                        escaped: false,
                    }
                }
            }
            State::LineComment => {
                if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
                    State::Code
                } else {
                    State::LineComment
                }
            }
            State::BlockComment => {
                if c == '*' && chars.next_if_eq(&'/').is_some() {
                    State::Code
                } else {
                    State::BlockComment
                }
            }
        };
    }
    deepest
}

/// Name and version taken from a schema URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaId {
    /// Schema name, such as `sky_projection`.
    pub name: String,
    /// Full version string, such as `1.0.0`.
    pub version: String,
    /// Major component of the version.
    pub major: u64,
}

/// Split a schema URL's last path segment into name and version at its last `-`.
///
/// Name and version must both be non-empty, as Python's `ArchiveInfo.from_schema_url`
/// requires, and the version must start with a major number.
/// The rest of the URL is not checked; [`crate::ArchiveInfo::from_schema_url`] checks the
/// form of the top-level URL an archive declares.
pub fn parse_schema_url(url: &str) -> Result<SchemaId> {
    let segment = url.rsplit('/').next().unwrap_or(url);
    let (name, version) = segment.rsplit_once('-').unwrap_or(("", ""));
    if name.is_empty() || version.is_empty() {
        return Err(Error::Invalid(format!(
            "Cannot parse schema name/version from URL {}.",
            crate::error::py_repr(url)
        )));
    }
    let major = version
        .split('.')
        .next()
        .and_then(|m| m.parse().ok())
        .ok_or_else(|| Error::Invalid(format!("schema URL {url:?} has a malformed version")))?;
    Ok(SchemaId {
        name: name.to_owned(),
        version: version.to_owned(),
        major,
    })
}

/// A JSON value the crate keeps without interpreting.
///
/// It keeps every token as parsed: `NaN` and `Infinity`, integers versus
/// floats, and key order.
/// `serde_json::Value` cannot be used because it turns `NaN` into null.
/// Floats compare bitwise, so a value containing `NaN` equals itself.
/// Text written with `json5::to_string` prints an integral float such as
/// `1.0` without a fractional part, so it reads back as an integer.
#[derive(Clone, Debug)]
pub enum Opaque {
    /// JSON null.
    Null,
    /// JSON boolean.
    Bool(bool),
    /// Integer that fits in `i64`.
    Int(i64),
    /// Integer above `i64::MAX`.
    UInt(u64),
    /// Number with a fractional part, an exponent, or a non-finite token.
    Float(f64),
    /// JSON string.
    String(String),
    /// JSON array.
    Array(Vec<Opaque>),
    /// JSON object, with entries in file order.
    Object(Vec<(String, Opaque)>),
}

impl PartialEq for Opaque {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Opaque::Null, Opaque::Null) => true,
            (Opaque::Bool(a), Opaque::Bool(b)) => a == b,
            (Opaque::Int(a), Opaque::Int(b)) => a == b,
            (Opaque::UInt(a), Opaque::UInt(b)) => a == b,
            (Opaque::Float(a), Opaque::Float(b)) => a.to_bits() == b.to_bits(),
            (Opaque::String(a), Opaque::String(b)) => a == b,
            (Opaque::Array(a), Opaque::Array(b)) => a == b,
            (Opaque::Object(a), Opaque::Object(b)) => a == b,
            _ => false,
        }
    }
}

impl Serialize for Opaque {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        match self {
            Opaque::Null => serializer.serialize_unit(),
            Opaque::Bool(v) => serializer.serialize_bool(*v),
            Opaque::Int(v) => serializer.serialize_i64(*v),
            Opaque::UInt(v) => serializer.serialize_u64(*v),
            Opaque::Float(v) => serializer.serialize_f64(*v),
            Opaque::String(v) => serializer.serialize_str(v),
            Opaque::Array(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            Opaque::Object(entries) => {
                let mut map = serializer.serialize_map(Some(entries.len()))?;
                for (key, value) in entries {
                    map.serialize_entry(key, value)?;
                }
                map.end()
            }
        }
    }
}

struct OpaqueVisitor;

impl<'de> Visitor<'de> for OpaqueVisitor {
    type Value = Opaque;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("any JSON value")
    }

    fn visit_unit<E: de::Error>(self) -> std::result::Result<Opaque, E> {
        Ok(Opaque::Null)
    }

    fn visit_none<E: de::Error>(self) -> std::result::Result<Opaque, E> {
        Ok(Opaque::Null)
    }

    fn visit_some<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<Opaque, D::Error> {
        Opaque::deserialize(deserializer)
    }

    fn visit_bool<E: de::Error>(self, v: bool) -> std::result::Result<Opaque, E> {
        Ok(Opaque::Bool(v))
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> std::result::Result<Opaque, E> {
        Ok(Opaque::Int(v))
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> std::result::Result<Opaque, E> {
        Ok(match i64::try_from(v) {
            Ok(v) => Opaque::Int(v),
            Err(_) => Opaque::UInt(v),
        })
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> std::result::Result<Opaque, E> {
        Ok(Opaque::Float(v))
    }

    fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<Opaque, E> {
        Ok(Opaque::String(v.to_owned()))
    }

    fn visit_string<E: de::Error>(self, v: String) -> std::result::Result<Opaque, E> {
        Ok(Opaque::String(v))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Opaque, A::Error> {
        let mut items = Vec::with_capacity(seq.size_hint().unwrap_or(0));
        while let Some(item) = seq.next_element()? {
            items.push(item);
        }
        Ok(Opaque::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Opaque, A::Error> {
        let mut entries = Vec::with_capacity(map.size_hint().unwrap_or(0));
        while let Some(entry) = map.next_entry()? {
            entries.push(entry);
        }
        Ok(Opaque::Object(entries))
    }
}

impl<'de> Deserialize<'de> for Opaque {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        deserializer.deserialize_any(OpaqueVisitor)
    }
}

/// Serde default for `min_read_version`, which is 1 when the field is absent.
pub(crate) fn one() -> u64 {
    1
}

#[cfg(test)]
mod tests {
    #[test]
    fn nesting_depth_ignores_strings_and_comments() {
        for (text, depth) in [
            ("1", 0),
            ("[]", 1),
            ("{\"a\": [[{}]]}", 4),
            ("[\"[[[\", '{{{', \"\\\"[[\", '\\'{{']", 1),
            ("[// [[[\n[]]", 2),
            ("[// [[[\r[]]", 2),
            ("[// [[[\u{2028}[]]", 2),
            ("[/* [[[ */ [] /*[*/]", 2),
            ("[/** [ **/[]]", 2),
            ("[1/2]", 1),
            ("]]][", 1),
            ("[\"unterminated [[[", 1),
        ] {
            assert_eq!(nesting_depth(text), depth, "{text:?}");
        }
    }

    #[test]
    fn every_json_fixture_is_within_the_nesting_limit() {
        fn visit(dir: &std::path::Path, count: &mut usize) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    visit(&path, count);
                } else if path.extension().is_some_and(|e| e == "json") {
                    let depth = nesting_depth(&std::fs::read_to_string(&path).unwrap());
                    assert!(depth <= MAX_NESTING_DEPTH, "{}: {depth}", path.display());
                    *count += 1;
                }
            }
        }
        let mut count = 0;
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        visit(&data.join("json"), &mut count);
        visit(&data.join("reference"), &mut count);
        assert!(count >= 40, "{count}");
    }

    #[test]
    fn parse_tree_limits_nesting() {
        let nest = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(parse_tree::<Opaque>(&nest(MAX_NESTING_DEPTH)).is_ok());
        assert!(matches!(
            parse_tree::<Opaque>(&nest(MAX_NESTING_DEPTH + 1)),
            Err(Error::Json(_))
        ));
        let objects = format!(
            "{}1{}",
            "{\"a\": ".repeat(MAX_NESTING_DEPTH + 1),
            "}".repeat(MAX_NESTING_DEPTH + 1)
        );
        assert!(matches!(
            parse_tree::<Opaque>(&objects),
            Err(Error::Json(_))
        ));
    }

    use std::fs;
    use std::path::PathBuf;

    use super::*;

    fn fixtures(schema: &str) -> Vec<(PathBuf, String)> {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/json")
            .join(schema);
        let mut paths: Vec<PathBuf> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        paths.sort();
        paths
            .into_iter()
            .map(|p| {
                let text = fs::read_to_string(&p).unwrap();
                (p, text)
            })
            .collect()
    }

    fn product_fixtures() -> Vec<(PathBuf, String)> {
        [
            "visit_image",
            "difference_image",
            "cell_coadd",
            "masked_image",
        ]
        .iter()
        .flat_map(|s| fixtures(s))
        .collect()
    }

    /// Parse `text` as `T`, serialize, re-parse and re-serialize; the two
    /// serialized strings must match.
    fn round_trip<T: DeserializeOwned + Serialize>(text: &str, what: &str) {
        let first: T = parse_tree(text).unwrap_or_else(|e| panic!("{what}: {e}"));
        let written = json5::to_string(&first).unwrap();
        let second: T = parse_tree(&written).unwrap_or_else(|e| panic!("{what}: {e}"));
        assert_eq!(written, json5::to_string(&second).unwrap(), "{what}");
    }

    #[test]
    fn core_nodes_have_no_unknown_fields() {
        for (path, text) in product_fixtures() {
            let what = path.display().to_string();
            let tree: Opaque = parse_tree(&text).unwrap();
            let Opaque::Object(entries) = tree else {
                panic!("{what}: not an object");
            };
            for (key, value) in entries {
                let node = json5::to_string(&value).unwrap();
                match key.as_str() {
                    "image" | "variance" => {
                        parse_tree::<ImageModel>(&node)
                            .unwrap_or_else(|e| panic!("{what} {key}: {e}"));
                    }
                    "mask" => {
                        parse_tree::<MaskModel>(&node)
                            .unwrap_or_else(|e| panic!("{what} {key}: {e}"));
                    }
                    "sky_projection" => {
                        parse_tree::<SkyProjectionModel>(&node)
                            .unwrap_or_else(|e| panic!("{what} {key}: {e}"));
                    }
                    _ => {}
                }
            }
        }
        for (path, text) in fixtures("image") {
            parse_tree::<ImageModel>(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        }
        for (path, text) in fixtures("mask") {
            parse_tree::<MaskModel>(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        }
        for (path, text) in fixtures("transform") {
            parse_tree::<TransformModel>(&text)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        }
        for (path, text) in fixtures("sky_projection") {
            parse_tree::<SkyProjectionModel>(&text)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        }
    }

    #[test]
    fn core_nodes_serialize_back() {
        for (path, text) in product_fixtures() {
            let what = path.display().to_string();
            let Opaque::Object(entries) = parse_tree::<Opaque>(&text).unwrap() else {
                panic!("{what}: not an object");
            };
            for (key, value) in entries {
                let node = json5::to_string(&value).unwrap();
                match key.as_str() {
                    "image" | "variance" => round_trip::<ImageModel>(&node, &what),
                    "mask" => round_trip::<MaskModel>(&node, &what),
                    "sky_projection" => round_trip::<SkyProjectionModel>(&node, &what),
                    _ => {}
                }
            }
        }
        for (path, text) in fixtures("image") {
            round_trip::<ImageModel>(&text, &path.display().to_string());
        }
        for (path, text) in fixtures("mask") {
            round_trip::<MaskModel>(&text, &path.display().to_string());
        }
        for (path, text) in fixtures("transform") {
            round_trip::<TransformModel>(&text, &path.display().to_string());
        }
        for (path, text) in fixtures("sky_projection") {
            round_trip::<SkyProjectionModel>(&text, &path.display().to_string());
        }
    }
}
