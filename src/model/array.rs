//! Models of the array nodes inside a tree.

use serde::{Deserialize, Serialize};

/// Element type of a stored array.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NumberType {
    /// Boolean.
    Bool,
    /// Unsigned 8-bit integer.
    Uint8,
    /// Unsigned 16-bit integer.
    Uint16,
    /// Unsigned 32-bit integer.
    Uint32,
    /// Unsigned 64-bit integer.
    Uint64,
    /// Signed 8-bit integer.
    Int8,
    /// Signed 16-bit integer.
    Int16,
    /// Signed 32-bit integer.
    Int32,
    /// Signed 64-bit integer.
    Int64,
    /// 32-bit float.
    Float32,
    /// 64-bit float.
    Float64,
}

/// Where an array's bytes live: a name within the archive or an ASDF block number.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum ArraySource {
    /// Name of the HDU, dataset or file member.
    Name(String),
    /// Index of an ASDF block.
    Block(u64),
}

/// Pointer to an array stored outside the JSON tree.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(test, serde(deny_unknown_fields))]
pub struct ArrayReference {
    /// Where the array is stored.
    pub source: ArraySource,
    /// Array shape.
    pub shape: Vec<usize>,
    /// Element type.
    pub datatype: NumberType,
    /// Byte order, when the archive records one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub byteorder: Option<String>,
}

/// Arbitrarily nested list of numbers or booleans.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Nested {
    /// Boolean element.
    Bool(bool),
    /// Numeric element.
    Num(f64),
    /// Nested list.
    List(Vec<Nested>),
}

/// Array whose values are written into the tree.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, serde(deny_unknown_fields))]
pub struct InlineArray {
    /// The values.
    pub data: Vec<Nested>,
    /// Element type.
    pub datatype: NumberType,
}

/// Image data: an array, possibly with a unit.
///
/// Variant order is the order serde tries them.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[cfg_attr(test, serde(deny_unknown_fields))]
#[serde(untagged)]
pub enum ArrayData {
    /// Referenced array with a unit.
    ReferenceQuantity {
        /// The array.
        value: ArrayReference,
        /// Unit string.
        unit: String,
    },
    /// Inline array with a unit.
    InlineQuantity {
        /// The array.
        value: InlineArray,
        /// Unit string.
        unit: String,
    },
    /// Referenced array.
    Reference(ArrayReference),
    /// Inline array.
    Inline(InlineArray),
}

/// An array without a unit.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum PlainArray {
    /// Referenced array.
    Reference(ArrayReference),
    /// Inline array.
    Inline(InlineArray),
}
