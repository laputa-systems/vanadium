//! VV, version one, then a preorder value tree. Counts, UTF-16LE byte
//! lengths and binary64 numbers are little-endian. Each object member
//! begins with an untagged string key immediately before its value.

use std::collections::BTreeSet;
use std::fmt;

use crate::wire::Reader;
use crate::{Error, Primitive, Utf16};

/// Maximum byte length of a primitive BigInt, including its optional minus sign.
pub const MAX_BIGINT_BYTES: usize = 1 << 20;

pub(super) fn bigint_len(bytes: u32) -> Result<usize, Error> {
    if bytes == 0 { return Err(Error::InvalidBigInt); }
    let len = usize::try_from(bytes).map_err(|_| Error::AttachmentTooLarge)?;
    if len > MAX_BIGINT_BYTES { return Err(Error::AttachmentTooLarge); }
    Ok(len)
}

impl Primitive {
    /// Borrow the canonical decimal spelling of a returned or thrown BigInt.
    ///
    /// The transport verifies the seal. The attachment contains ASCII digits
    /// with a leading minus only for negative values, no leading zeros and no
    /// JavaScript `n` suffix. Zero is always `0`.
    ///
    /// ```
    /// use web_protocol::Primitive;
    /// let value = Primitive::BigInt { bytes: 17 };
    /// assert_eq!(value.bigint_text(b"-9007199254740993")?, "-9007199254740993");
    /// # Ok::<(), web_protocol::Error>(())
    /// ```
    ///
    /// # Errors
    /// Rejects other primitive kinds, mismatched lengths, values larger than
    /// [`MAX_BIGINT_BYTES`] and noncanonical or empty attachments.
    pub fn bigint_text(self, body: &[u8]) -> Result<&str, Error> {
        let Self::BigInt { bytes } = self else { return Err(Error::UnexpectedReply) };
        let len = bigint_len(bytes)?;
        if body.len() < len { return Err(Error::Truncated); }
        if body.len() > len { return Err(Error::TrailingData); }
        let text = std::str::from_utf8(body).map_err(|_| Error::InvalidBigInt)?;
        if text == "0" { return Ok(text); }
        let digits = text.strip_prefix('-').unwrap_or(text);
        if digits.is_empty() || digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::InvalidBigInt);
        }
        Ok(text)
    }
}

/// Maximum encoded size including the attachment header.
pub const MAX_VALUE_BYTES: usize = 1 << 20;
/// Maximum depth of any node. The root has depth one.
pub const MAX_VALUE_DEPTH: usize = 64;
/// Maximum nodes, including the root and excluding object member names.
pub const MAX_VALUE_NODES: usize = 16_384;

const MAGIC: [u8; 3] = *b"VV\x01";
const NULL: u8 = 1;
const FALSE: u8 = 2;
const TRUE: u8 = 3;
const NUMBER: u8 = 4;
const STRING: u8 = 5;
const ARRAY: u8 = 6;
const OBJECT: u8 = 7;
pub(super) const MIN_BYTES: u32 = (MAGIC.len() + 5) as u32;

/// Failure to copy a completed evaluation result by value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValueFailure {
    /// A cyclic or excessively deep chain of objects.
    Chain,
    /// A value cannot be represented in the tree.
    Unsupported,
    /// An internal failure while reading the result.
    Internal,
}

impl fmt::Display for ValueFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Chain => "inspector object chain is cyclic or too deep",
            Self::Unsupported => "unsupported inspector value",
            Self::Internal => "failed to copy inspector value",
        })
    }
}

impl std::error::Error for ValueFailure {}

/// An inert tree detached from the page heap.
///
/// The root must be an array or object. BigInts are only supported as top-level
/// [`Primitive`] results. Object names are unique and retain insertion order. Strings and
/// names preserve all UTF-16 code units, including lone surrogates.
///
/// Start the [`MAX_VALUE_BYTES`] budget with 3 bytes for the header. Count
/// each null or boolean as 1 byte, each finite number as 9, each array or
/// object as 5 plus its children, and each string as 5 plus 2 per code unit.
/// Each object name adds 4 bytes plus 2 per code unit. Charge the root
/// against both [`MAX_VALUE_NODES`] and [`MAX_VALUE_DEPTH`].
#[derive(Clone, Debug, PartialEq)]
pub enum InspectorValue {
    Null,
    Boolean(bool),
    Number(f64),
    String(Vec<u16>),
    Array(Vec<Self>),
    Object(Vec<(Vec<u16>, Self)>),
}

fn claim(children: usize, depth: usize, remaining: &mut usize) -> Result<(), Error> {
    if children > 0 && depth >= MAX_VALUE_DEPTH { return Err(Error::InvalidValue); }
    // Reserve all siblings before descending so a child cannot spend
    // the node budget already committed to its parent's allocation.
    *remaining = remaining.checked_sub(children).ok_or(Error::InvalidValue)?;
    Ok(())
}

fn charge(bytes: &mut usize, cost: usize) -> Result<(), Error> {
    *bytes = bytes.checked_sub(cost).ok_or(Error::AttachmentTooLarge)?;
    Ok(())
}

fn measure(value: &InspectorValue, depth: usize, nodes: &mut usize, bytes: &mut usize) -> Result<(), Error> {
    charge(bytes, 1)?;
    match value {
        InspectorValue::Null | InspectorValue::Boolean(_) => Ok(()),
        InspectorValue::Number(n) if !n.is_finite() => Err(Error::InvalidValue),
        InspectorValue::Number(_) => charge(bytes, 8),
        InspectorValue::String(text) => charge(bytes, 4 + std::mem::size_of_val(text.as_slice())),
        InspectorValue::Array(items) => {
            charge(bytes, 4)?;
            claim(items.len(), depth, nodes)?;
            for item in items { measure(item, depth + 1, nodes, bytes)?; }
            Ok(())
        }
        InspectorValue::Object(fields) => {
            charge(bytes, 4)?;
            claim(fields.len(), depth, nodes)?;
            let mut names = BTreeSet::new();
            for (name, item) in fields {
                charge(bytes, 4 + std::mem::size_of_val(name.as_slice()))?;
                if !names.insert(name) { return Err(Error::InvalidValue); }
                measure(item, depth + 1, nodes, bytes)?;
            }
            Ok(())
        }
    }
}

fn write_text(out: &mut Vec<u8>, text: &[u16]) {
    out.extend_from_slice(&(std::mem::size_of_val(text) as u32).to_le_bytes());
    for unit in text { out.extend_from_slice(&unit.to_le_bytes()); }
}

fn write(out: &mut Vec<u8>, value: &InspectorValue) {
    match value {
        InspectorValue::Null => out.push(NULL),
        InspectorValue::Boolean(b) => out.push(if *b { TRUE } else { FALSE }),
        InspectorValue::Number(n) => {
            out.push(NUMBER);
            out.extend_from_slice(&n.to_le_bytes());
        }
        InspectorValue::String(text) => {
            out.push(STRING);
            write_text(out, text);
        }
        InspectorValue::Array(items) => {
            out.push(ARRAY);
            out.extend_from_slice(&(items.len() as u32).to_le_bytes());
            for item in items { write(out, item); }
        }
        InspectorValue::Object(fields) => {
            out.push(OBJECT);
            out.extend_from_slice(&(fields.len() as u32).to_le_bytes());
            for (name, item) in fields {
                write_text(out, name);
                write(out, item);
            }
        }
    }
}

/// Encode one [`crate::FromPage::ByValue`] attachment after validating the tree.
///
/// ```
/// use web_protocol::{InspectorValue, encode_value, decode_value};
/// let value = InspectorValue::Array(vec![InspectorValue::String(vec![0xd800])]);
/// assert_eq!(decode_value(&encode_value(&value)?)?, value);
/// # Ok::<(), web_protocol::Error>(())
/// ```
///
/// # Errors
/// Rejects primitive roots, duplicate names, non-finite numbers and trees
/// exceeding the byte, depth or node limits.
pub fn encode_value(value: &InspectorValue) -> Result<Vec<u8>, Error> {
    if !matches!(value, InspectorValue::Array(_) | InspectorValue::Object(_)) {
        return Err(Error::InvalidValue);
    }
    let mut bytes = MAX_VALUE_BYTES - MAGIC.len();
    let mut nodes = MAX_VALUE_NODES - 1;
    measure(value, 1, &mut nodes, &mut bytes)?;
    let mut out = Vec::with_capacity(MAX_VALUE_BYTES - bytes);
    out.extend_from_slice(&MAGIC);
    write(&mut out, value);
    Ok(out)
}

fn text_bytes<'a>(reader: &mut Reader<'a>) -> Result<&'a [u8], Error> {
    let len = reader.number()? as usize;
    let (text, tail) = reader.0.split_at_checked(len).ok_or(Error::Truncated)?;
    reader.0 = tail;
    Ok(text)
}

fn read(reader: &mut Reader<'_>, depth: usize, nodes: &mut usize) -> Result<InspectorValue, Error> {
    let tag = reader.byte()?;
    if depth == 1 && !matches!(tag, ARRAY | OBJECT) { return Err(Error::InvalidValue); }
    Ok(match tag {
        NULL => InspectorValue::Null,
        FALSE | TRUE => InspectorValue::Boolean(tag == TRUE),
        NUMBER => {
            let n = f64::from_le_bytes(reader.read()?);
            if !n.is_finite() { return Err(Error::InvalidValue); }
            InspectorValue::Number(n)
        }
        STRING => InspectorValue::String(Utf16::String.decode(text_bytes(reader)?)?),
        ARRAY | OBJECT => {
            let count = reader.number()? as usize;
            claim(count, depth, nodes)?;
            let minimum = if tag == OBJECT { 5 } else { 1 };
            if count * minimum > reader.0.len() { return Err(Error::Truncated); }
            if tag == ARRAY {
                let mut items = Vec::with_capacity(count);
                for _ in 0..count { items.push(read(reader, depth + 1, nodes)?); }
                InspectorValue::Array(items)
            } else {
                let mut fields = Vec::with_capacity(count);
                let mut names = BTreeSet::new();
                for _ in 0..count {
                    let name = text_bytes(reader)?;
                    if !names.insert(name) { return Err(Error::InvalidValue); }
                    fields.push((Utf16::String.decode(name)?, read(reader, depth + 1, nodes)?));
                }
                InspectorValue::Object(fields)
            }
        }
        _ => return Err(Error::InvalidValue),
    })
}

/// Decode one complete sealed attachment after the transport checks its size.
///
/// # Errors
/// Rejects malformed framing, invalid tags or lengths, trailing bytes and
/// all trees rejected by [`encode_value`].
pub fn decode_value(bytes: &[u8]) -> Result<InspectorValue, Error> {
    if bytes.len() > MAX_VALUE_BYTES { return Err(Error::AttachmentTooLarge); }
    let mut reader = Reader(bytes);
    if reader.read()? != MAGIC { return Err(Error::InvalidHeader); }
    let mut nodes = MAX_VALUE_NODES - 1;
    let value = read(&mut reader, 1, &mut nodes)?;
    reader.finish()?;
    Ok(value)
}
