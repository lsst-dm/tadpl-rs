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

impl NumberType {
    /// Whether the type is a signed or unsigned integer, as Python's `is_integer` decides;
    /// `bool` is not.
    pub fn is_integer(self) -> bool {
        matches!(self.kind(), 'i' | 'u')
    }

    /// The numpy kind character of the type.
    pub(crate) fn kind(self) -> char {
        match self {
            NumberType::Bool => 'b',
            NumberType::Uint8 | NumberType::Uint16 | NumberType::Uint32 | NumberType::Uint64 => 'u',
            NumberType::Int8 | NumberType::Int16 | NumberType::Int32 | NumberType::Int64 => 'i',
            NumberType::Float32 | NumberType::Float64 => 'f',
        }
    }

    /// The type's name as the tree writes it, such as `uint8`.
    pub fn name(self) -> &'static str {
        match self {
            NumberType::Bool => "bool",
            NumberType::Uint8 => "uint8",
            NumberType::Uint16 => "uint16",
            NumberType::Uint32 => "uint32",
            NumberType::Uint64 => "uint64",
            NumberType::Int8 => "int8",
            NumberType::Int16 => "int16",
            NumberType::Int32 => "int32",
            NumberType::Int64 => "int64",
            NumberType::Float32 => "float32",
            NumberType::Float64 => "float64",
        }
    }
}

impl std::fmt::Display for NumberType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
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

impl InlineArray {
    /// The array's shape, read from the first element at each level of nesting,
    /// as Python's `InlineArrayModel.shape` reads it.
    ///
    /// An empty list contributes a zero and ends the shape.
    pub fn shape(&self) -> Vec<usize> {
        let mut shape = Vec::new();
        let mut level = self.data.as_slice();
        loop {
            shape.push(level.len());
            match level.first() {
                Some(Nested::List(inner)) => level = inner,
                _ => return shape,
            }
        }
    }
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

impl PlainArray {
    /// The array's shape: the declared shape of a reference or the nesting of inline values.
    pub fn shape(&self) -> Vec<usize> {
        self.as_array_model().shape()
    }

    /// The array, borrowed.
    pub fn as_array_model(&self) -> ArrayModel<'_> {
        match self {
            PlainArray::Reference(reference) => ArrayModel::Reference(reference),
            PlainArray::Inline(inline) => ArrayModel::Inline(inline),
        }
    }
}

impl ArrayData {
    /// The array without its unit, borrowed.
    pub fn array(&self) -> ArrayModel<'_> {
        match self {
            ArrayData::ReferenceQuantity { value, .. } | ArrayData::Reference(value) => {
                ArrayModel::Reference(value)
            }
            ArrayData::InlineQuantity { value, .. } | ArrayData::Inline(value) => {
                ArrayModel::Inline(value)
            }
        }
    }

    /// The unit, when the node records one.
    pub fn unit(&self) -> Option<&str> {
        match self {
            ArrayData::ReferenceQuantity { unit, .. } | ArrayData::InlineQuantity { unit, .. } => {
                Some(unit)
            }
            ArrayData::Reference(_) | ArrayData::Inline(_) => None,
        }
    }
}

/// An array node borrowed from a model: a reference to stored data or values in the tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArrayModel<'a> {
    /// Referenced array.
    Reference(&'a ArrayReference),
    /// Inline array.
    Inline(&'a InlineArray),
}

impl ArrayModel<'_> {
    /// The array's shape: the declared shape of a reference or the nesting of inline values.
    pub fn shape(&self) -> Vec<usize> {
        match self {
            ArrayModel::Reference(reference) => reference.shape.clone(),
            ArrayModel::Inline(inline) => inline.shape(),
        }
    }
}
