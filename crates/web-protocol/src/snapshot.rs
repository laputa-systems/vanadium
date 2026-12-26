//! VS, version, u32 node count, then a u32 key, u32 parent and kind byte per node.
//! All integers are little-endian. Element payloads are a tag, u8 attribute
//! count and ordered name/value pairs. Names have u8 byte lengths. Attribute
//! values, text and comment data have u32 byte lengths. All strings are UTF-8.

use crate::wire::Reader;
use crate::{Error, MAX_DOM};
use std::num::NonZeroU32;

/// Maximum number of nodes in one document, including the document itself.
pub const MAX_NODES: usize = 8192;
const MAX_NAME: usize = 128;
const MAX_ATTRIBUTES: usize = 64;
const MAGIC: [u8; 3] = *b"VS\x02";
const HEADER: usize = MAGIC.len() + 4;
const RECORD: usize = 4 + 4 + 1;
// Header, document and element with a one-byte name and no attributes.
pub(super) const MIN_BYTES: u32 = (HEADER + 2 * RECORD + 3) as u32;

const DOCUMENT: u8 = 1;
const DOCTYPE: u8 = 2;
const ELEMENT: u8 = 3;
const TEXT: u8 = 4;
const COMMENT: u8 = 5;

/// One live DOM node. Its preorder index is local to this snapshot.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Node {
    /// Stable creation number within the current document, from 1 through
    /// [MAX_NODES]. The document has key 1. Keys can have gaps and appear
    /// in any order after the document. They expire on document replacement.
    pub key: NonZeroU32,
    /// Index of an ancestor still open in preorder. The document points to itself.
    pub parent: u32,
    pub kind: NodeKind,
}

/// Snapshot data independent of the page's heap. Element tags and attribute
/// names use normalized HTML spelling, at most 128 bytes each. An element
/// carries at most 64 attributes in document order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NodeKind {
    Document,
    Doctype,
    Element { tag: String, attributes: Vec<(String, String)> },
    Text(String),
    Comment(String),
}

fn check_name(name: &str) -> Result<(), Error> {
    if name.is_empty() || name.len() > MAX_NAME || name.bytes().any(|b|
        b.is_ascii_uppercase() || b.is_ascii_whitespace() || matches!(b, 0 | b'/' | b'>')
    ) {
        return Err(Error::InvalidSnapshot);
    }
    Ok(())
}

impl Node {
    /// Encoded bytes for the snapshot header and all key, parent and kind fields.
    /// The count includes the document. Add the payload of every element, text
    /// and comment node, even when its data is empty.
    ///
    /// # Errors
    /// Rejects counts outside the range from two through [MAX_NODES].
    pub fn snapshot_overhead(count: usize) -> Result<usize, Error> {
        if !(2..=MAX_NODES).contains(&count) { return Err(Error::InvalidSnapshot); }
        Ok(HEADER + count * RECORD)
    }
}

impl NodeKind {
    /// Encoded bytes for a text or comment payload, including its length field.
    ///
    /// # Errors
    /// Returns [Error::AttachmentTooLarge] if the payload alone exceeds [MAX_DOM].
    pub fn text_payload_len(text: &str) -> Result<usize, Error> {
        if text.len() > MAX_DOM - 4 { return Err(Error::AttachmentTooLarge); }
        Ok(4 + text.len())
    }

    /// Encoded bytes for the tag, attribute count, names, values and all length
    /// fields. The inputs are borrowed so callers can check limits before copying.
    ///
    /// # Errors
    /// Rejects invalid names, duplicate or excessive attributes and oversized payloads.
    pub fn element_payload_len(tag: &str, attributes: &[(String, String)]) -> Result<usize, Error> {
        check_name(tag)?;
        if attributes.len() > MAX_ATTRIBUTES { return Err(Error::InvalidSnapshot); }
        let mut size = 2 + tag.len();
        for (i, (name, value)) in attributes.iter().enumerate() {
            check_name(name)?;
            if attributes[..i].iter().any(|(key, _)| key == name) {
                return Err(Error::InvalidSnapshot);
            }
            size += 1 + name.len() + Self::text_payload_len(value)?;
            if size > MAX_DOM { return Err(Error::AttachmentTooLarge); }
        }
        Ok(size)
    }
}

// The stack contains only containers on the current branch. Once popped,
// a node cannot become the parent of any later record.
fn validated_size(nodes: &[Node]) -> Result<usize, Error> {
    let mut size = Node::snapshot_overhead(nodes.len())?;
    if !matches!(nodes.first(), Some(Node { key: NonZeroU32::MIN, parent: 0, kind: NodeKind::Document })) {
        return Err(Error::InvalidSnapshot);
    }
    let mut seen = [false; MAX_NODES + 1];
    seen[1] = true;
    let mut ancestors = vec![0];
    let mut doctype = false;
    let mut root = false;
    for (index, Node { key, parent, kind }) in nodes.iter().enumerate().skip(1) {
        let slot = seen.get_mut(key.get() as usize).ok_or(Error::InvalidSnapshot)?;
        if *slot { return Err(Error::InvalidSnapshot); }
        *slot = true;
        while ancestors.last() != Some(parent) {
            ancestors.pop().ok_or(Error::InvalidSnapshot)?;
        }
        match kind {
            NodeKind::Document => return Err(Error::InvalidSnapshot),
            NodeKind::Doctype => {
                if *parent != 0 || doctype || root { return Err(Error::InvalidSnapshot); }
                doctype = true;
            }
            NodeKind::Element { tag, attributes } => {
                if *parent == 0 {
                    if root { return Err(Error::InvalidSnapshot); }
                    root = true;
                }
                ancestors.push(index as u32);
                size += NodeKind::element_payload_len(tag, attributes)?;
            }
            NodeKind::Text(_) if *parent == 0 => return Err(Error::InvalidSnapshot),
            NodeKind::Text(data) | NodeKind::Comment(data) => size += NodeKind::text_payload_len(data)?,
        }
        if size > MAX_DOM { return Err(Error::AttachmentTooLarge); }
    }
    if !root { return Err(Error::InvalidSnapshot); }
    Ok(size)
}

fn write_name(out: &mut Vec<u8>, name: &str) {
    out.push(name.len() as u8);
    out.extend_from_slice(name.as_bytes());
}

fn write_value(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&(value.len() as u32).to_le_bytes());
    out.extend_from_slice(value.as_bytes());
}

/// Encode the live document for [crate::FromPage::Snapshot].
///
/// The document must have one element and may have comments and a single
/// doctype before the element. Only elements and the document have children.
///
/// ```
/// use std::num::NonZeroU32;
/// use web_protocol::{Node, NodeKind, decode_snapshot, encode_snapshot};
/// let nodes = [
///     Node { key: NonZeroU32::MIN, parent: 0, kind: NodeKind::Document },
///     Node { key: NonZeroU32::new(7).unwrap(), parent: 0,
///         kind: NodeKind::Element { tag: "html".into(), attributes: vec![] } },
/// ];
/// assert_eq!(decode_snapshot(&encode_snapshot(&nodes)?)?, nodes);
/// # Ok::<(), web_protocol::Error>(())
/// ```
///
/// # Errors
/// Rejects invalid keys, preorder, names, duplicate attributes and exceeded limits
/// before allocating the output attachment.
pub fn encode_snapshot(nodes: &[Node]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(validated_size(nodes)?);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&(nodes.len() as u32).to_le_bytes());
    for Node { key, parent, kind } in nodes {
        out.extend_from_slice(&key.get().to_le_bytes());
        out.extend_from_slice(&parent.to_le_bytes());
        match kind {
            NodeKind::Document => out.push(DOCUMENT),
            NodeKind::Doctype => out.push(DOCTYPE),
            NodeKind::Element { tag, attributes } => {
                out.push(ELEMENT);
                write_name(&mut out, tag);
                out.push(attributes.len() as u8);
                for (name, value) in attributes {
                    write_name(&mut out, name);
                    write_value(&mut out, value);
                }
            }
            NodeKind::Text(data) | NodeKind::Comment(data) => {
                out.push(if matches!(kind, NodeKind::Text(_)) { TEXT } else { COMMENT });
                write_value(&mut out, data);
            }
        }
    }
    Ok(out)
}

fn read_name(reader: &mut Reader<'_>) -> Result<String, Error> {
    let len = usize::from(reader.byte()?);
    if !(1..=MAX_NAME).contains(&len) { return Err(Error::InvalidSnapshot); }
    reader.utf8(len)
}

fn read_value(reader: &mut Reader<'_>) -> Result<String, Error> {
    let len = usize::try_from(reader.number()?).map_err(|_| Error::AttachmentTooLarge)?;
    reader.utf8(len)
}

/// Decode one complete sealed tree after the transport checks its declared size.
///
/// # Errors
/// Rejects malformed framing, invalid UTF-8, unknown kinds, trailing data,
/// and all trees that [encode_snapshot] would reject.
pub fn decode_snapshot(bytes: &[u8]) -> Result<Vec<Node>, Error> {
    if bytes.len() > MAX_DOM { return Err(Error::AttachmentTooLarge); }
    let mut reader = Reader(bytes);
    if reader.read()? != MAGIC { return Err(Error::InvalidHeader); }
    let count = reader.number()? as usize;
    if bytes.len() < Node::snapshot_overhead(count)? { return Err(Error::Truncated); }
    let mut nodes = Vec::with_capacity(count);
    for _ in 0..count {
        let key = NonZeroU32::new(reader.number()?).ok_or(Error::InvalidSnapshot)?;
        let parent = reader.number()?;
        let kind = match reader.byte()? {
            DOCUMENT => NodeKind::Document,
            DOCTYPE => NodeKind::Doctype,
            ELEMENT => {
                let tag = read_name(&mut reader)?;
                let len = usize::from(reader.byte()?);
                if len > MAX_ATTRIBUTES { return Err(Error::InvalidSnapshot); }
                let mut attributes = Vec::new();
                for _ in 0..len {
                    attributes.push((read_name(&mut reader)?, read_value(&mut reader)?));
                }
                NodeKind::Element { tag, attributes }
            }
            TEXT => NodeKind::Text(read_value(&mut reader)?),
            COMMENT => NodeKind::Comment(read_value(&mut reader)?),
            _ => return Err(Error::InvalidSnapshot),
        };
        nodes.push(Node { key, parent, kind });
    }
    reader.finish()?;
    validated_size(&nodes)?;
    Ok(nodes)
}
