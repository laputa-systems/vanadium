//! VC version 1 uses a state byte and, for nonempty batches, a u32 count.
//! Each edit begins with its tag and node key. Keys and UTF-8 byte lengths
//! are little-endian u32. The optional next sibling uses zero for append.

use crate::{Error, MAX_NODES, wire::Reader};
use std::num::NonZeroU32;

const MAGIC: [u8; 3] = *b"VC\x01";
const HEADER: usize = MAGIC.len() + 1;
const DISABLED: u8 = 0;
const OVERFLOW: u8 = 1;
const EMPTY: u8 = 2;
const BATCH: u8 = 3;

const SET: u8 = 1;
const REMOVE: u8 = 2;
const CHARACTER: u8 = 3;
const MOVE: u8 = 4;
const MAX_NAME: usize = 128;
const COUNT: usize = 4;
const SHORTEST: usize = 1 + 4 + 4;
const LONGEST_PREFIX: usize = 1 + 4 + 4 + 4;

/// Maximum number of records in a single drain.
pub const MAX_CHANGES: usize = 4096;
/// Maximum aggregate UTF-8 bytes of names, attribute values and character data.
pub const MAX_CHANGE_BYTES: usize = 1 << 20;
/// Maximum sealed change attachment including all record headers and lengths.
pub const MAX_CHANGE_ATTACHMENT: usize = HEADER + COUNT + MAX_CHANGES * LONGEST_PREFIX + MAX_CHANGE_BYTES;

/// One committed edit using stable document-local [keys](crate::Node::key).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Change {
    /// Set a normalized attribute or remove it when the value is absent.
    Attribute { node: NonZeroU32, name: String, value: Option<String> },
    /// Replace the data of a text or comment node, including identical writes.
    CharacterData { node: NonZeroU32, data: String },
    /// Remove the subtree and reinsert under this parent, even at the same position.
    /// The following sibling is `before`, absent for append.
    Move { node: NonZeroU32, parent: NonZeroU32, before: Option<NonZeroU32> },
}

/// State of the document's single observation stream at drain time.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Changes {
    /// The page has no active observer.
    Disabled,
    /// Invalidate the previous baseline and request a new observation.
    Overflow,
    /// Apply the edits in order to the preceding state.
    Batch(Vec<Change>),
}

pub(super) fn check_length(len: usize) -> Result<(), Error> {
    if len > MAX_CHANGE_ATTACHMENT { return Err(Error::AttachmentTooLarge); }
    if len != HEADER && len < HEADER + COUNT + SHORTEST { return Err(Error::InvalidChanges); }
    Ok(())
}

fn check_key(key: NonZeroU32) -> Result<(), Error> {
    if key == NonZeroU32::MIN || key.get() as usize > MAX_NODES { return Err(Error::InvalidChanges); }
    Ok(())
}

fn validated_size(records: &[Change]) -> Result<usize, Error> {
    if records.len() > MAX_CHANGES { return Err(Error::InvalidChanges); }
    if records.is_empty() { return Ok(HEADER); }
    let mut size = HEADER + COUNT;
    let mut remaining = MAX_CHANGE_BYTES;
    for record in records {
        let (node, prefix, payload) = match record {
            Change::Attribute { node, name, value } => {
                if name.is_empty() || name.len() > MAX_NAME || name.bytes().any(|b|
                    b.is_ascii_uppercase() || b.is_ascii_whitespace() || matches!(b, 0 | b'/' | b'>')
                ) {
                    return Err(Error::InvalidChanges);
                }
                // HTML parsing permits a leading equals sign in an attribute
                // name. Such a name can be removed but cannot be set by script.
                if let Some(i) = name.find('=') && (value.is_some() || i != 0 || name[1..].contains('=')) {
                    return Err(Error::InvalidChanges);
                }
                let prefix = if value.is_some() { LONGEST_PREFIX } else { SHORTEST };
                (*node, prefix, name.len() + value.as_ref().map_or(0, String::len))
            }
            Change::CharacterData { node, data } => (*node, SHORTEST, data.len()),
            Change::Move { node, parent, before } => {
                if parent.get() as usize > MAX_NODES || parent == node { return Err(Error::InvalidChanges); }
                if let Some(sibling) = before {
                    check_key(*sibling)?;
                    if sibling == parent || sibling == node { return Err(Error::InvalidChanges); }
                }
                (*node, LONGEST_PREFIX, 0)
            }
        };
        check_key(node)?;
        remaining = remaining.checked_sub(payload).ok_or(Error::AttachmentTooLarge)?;
        size += prefix + payload;
    }
    Ok(size)
}

fn text(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&(value.len() as u32).to_le_bytes());
    out.extend_from_slice(value.as_bytes());
}

/// Encode the complete observation result for a sealed attachment.
///
/// ```
/// use web_protocol::{Change, Changes, decode_changes, encode_changes};
/// let edits = Changes::Batch(vec![Change::CharacterData {
///     node: std::num::NonZeroU32::new(7).ok_or(web_protocol::Error::InvalidNode)?,
///     data: "new text".into(),
/// }]);
/// let attachment = encode_changes(&edits)?;
/// assert_eq!(decode_changes(&attachment)?, edits);
/// # Ok::<(), web_protocol::Error>(())
/// ```
///
/// # Errors
/// Rejects excessive record counts or payload, invalid attribute names,
/// out-of-range keys and impossible local move relationships.
pub fn encode_changes(changes: &Changes) -> Result<Vec<u8>, Error> {
    let (state, records): (u8, &[Change]) = match changes {
        Changes::Disabled => (DISABLED, &[]),
        Changes::Overflow => (OVERFLOW, &[]),
        Changes::Batch(records) if records.is_empty() => (EMPTY, &[]),
        Changes::Batch(records) => (BATCH, records),
    };
    let mut out = Vec::with_capacity(validated_size(records)?);
    out.extend_from_slice(&MAGIC);
    out.push(state);
    if !records.is_empty() { out.extend_from_slice(&(records.len() as u32).to_le_bytes()); }
    for record in records {
        match record {
            Change::Attribute { node, name, value } => {
                out.push(if value.is_some() { SET } else { REMOVE });
                out.extend_from_slice(&node.get().to_le_bytes());
                text(&mut out, name);
                if let Some(value) = value { text(&mut out, value); }
            }
            Change::CharacterData { node, data } => {
                out.push(CHARACTER);
                out.extend_from_slice(&node.get().to_le_bytes());
                text(&mut out, data);
            }
            Change::Move { node, parent, before } => {
                out.push(MOVE);
                out.extend_from_slice(&node.get().to_le_bytes());
                out.extend_from_slice(&parent.get().to_le_bytes());
                out.extend_from_slice(&before.map_or(0, NonZeroU32::get).to_le_bytes());
            }
        }
    }
    Ok(out)
}

fn read_text(reader: &mut Reader<'_>, max: usize) -> Result<String, Error> {
    let len = reader.number()? as usize;
    if len > max { return Err(Error::AttachmentTooLarge); }
    reader.utf8(len)
}

fn read_batch(reader: &mut Reader<'_>) -> Result<Changes, Error> {
    let count = reader.number()? as usize;
    if !(1..=MAX_CHANGES).contains(&count) { return Err(Error::InvalidChanges); }
    if reader.0.len() < count * SHORTEST { return Err(Error::Truncated); }
    let mut records = Vec::with_capacity(count);
    for _ in 0..count {
        let tag = reader.byte()?;
        let node = NonZeroU32::new(reader.number()?).ok_or(Error::InvalidChanges)?;
        records.push(match tag {
            SET | REMOVE => Change::Attribute {
                node, name: read_text(reader, MAX_NAME)?,
                value: if tag == SET { Some(read_text(reader, MAX_CHANGE_BYTES)?) } else { None },
            },
            CHARACTER => Change::CharacterData { node, data: read_text(reader, MAX_CHANGE_BYTES)? },
            MOVE => Change::Move {
                node, parent: NonZeroU32::new(reader.number()?).ok_or(Error::InvalidChanges)?,
                before: NonZeroU32::new(reader.number()?),
            },
            _ => return Err(Error::InvalidChanges),
        });
    }
    validated_size(&records)?;
    Ok(Changes::Batch(records))
}

/// Decode one complete sealed observation result.
///
/// The caller must check membership, node kinds and ancestry against the
/// current document as each edit is applied. Discard the baseline on failure.
///
/// # Errors
/// Returns the errors of [`encode_changes`] or a malformed attachment error
/// for invalid version, lengths, tags, UTF-8, truncation or trailing bytes.
pub fn decode_changes(bytes: &[u8]) -> Result<Changes, Error> {
    check_length(bytes.len())?;
    let mut reader = Reader(bytes);
    if reader.read()? != MAGIC { return Err(Error::InvalidHeader); }
    let changes = match reader.byte()? {
        DISABLED => Changes::Disabled,
        OVERFLOW => Changes::Overflow,
        EMPTY => Changes::Batch(Vec::new()),
        BATCH => read_batch(&mut reader)?,
        _ => return Err(Error::InvalidChanges),
    };
    reader.finish()?;
    Ok(changes)
}
