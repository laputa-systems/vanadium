//! VB, version, u32 count, then a u32 node and four rectangles per record.
//! VR, version, u32 count, then one rectangle per inline or block fragment.
//! Content, padding, border and margin each store x, y, width and height as
//! IEEE 754 binary64 values. All numbers are little-endian.

use crate::wire::Reader;
use crate::{Error, MAX_NODES, validate_node};

const MAGIC: [u8; 3] = *b"VB\x01";
const RECT_MAGIC: [u8; 3] = *b"VR\x01";
const HEADER: usize = MAGIC.len() + 4;
const RECT_BYTES: usize = 4 * 8;
const RECORD: usize = 4 + 4 * RECT_BYTES;

/// Maximum inline fragment budget of a document in web-layout.
pub const MAX_RECTS: usize = 64 << 10;
/// Maximum sealed attachment size for one node's viewport rectangles.
pub const MAX_RECT_BYTES: usize = HEADER + MAX_RECTS * RECT_BYTES;

/// Maximum size of a sealed box attachment, one record per non-document node.
pub const MAX_BOX_BYTES: usize = HEADER + (MAX_NODES - 1) * RECORD;
/// Absolute limit in CSS pixels per coordinate or extent, allowing for sums
/// of layout offsets even when the resulting box extends beyond the viewport.
pub const MAX_BOX_COORDINATE: f64 = 67_108_864.0;

/// Viewport-relative CSS pixels. Coordinates can be negative. Extents must
/// be nonnegative and all components finite within [`MAX_BOX_COORDINATE`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// One laid-out element. Hidden nodes can leave gaps in document order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxModel {
    /// Nonzero preorder number in the corresponding document snapshot.
    pub node: u32,
    pub content: Rect,
    pub padding: Rect,
    pub border: Rect,
    /// Negative margins may shrink this rectangle to zero on either axis.
    pub margin: Rect,
}

pub(super) fn record_count(len: usize) -> Result<usize, Error> {
    count(len, MAX_BOX_BYTES, RECORD)
}

pub(super) fn rect_count(len: usize) -> Result<usize, Error> {
    count(len, MAX_RECT_BYTES, RECT_BYTES)
}

fn count(len: usize, limit: usize, stride: usize) -> Result<usize, Error> {
    if len > limit { return Err(Error::AttachmentTooLarge); }
    let body = len.checked_sub(HEADER).ok_or(Error::Truncated)?;
    if body % stride != 0 { return Err(Error::InvalidBoxes); }
    Ok(body / stride)
}

impl Rect {
    fn validate(self) -> Result<(), Error> {
        let coordinate = -MAX_BOX_COORDINATE..=MAX_BOX_COORDINATE;
        let extent = 0.0..=MAX_BOX_COORDINATE;
        if !coordinate.contains(&self.x) || !coordinate.contains(&self.y)
            || !extent.contains(&self.width) || !extent.contains(&self.height) {
            return Err(Error::InvalidBoxes);
        }
        Ok(())
    }

    fn write(self, out: &mut Vec<u8>) {
        for value in [self.x, self.y, self.width, self.height] {
            out.extend_from_slice(&value.to_le_bytes());
        }
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self, Error> {
        Ok(Self {
            x: f64::from_le_bytes(reader.read()?),
            y: f64::from_le_bytes(reader.read()?),
            width: f64::from_le_bytes(reader.read()?),
            height: f64::from_le_bytes(reader.read()?),
        })
    }
}

impl BoxModel {
    fn rectangles(&self) -> [Rect; 4] {
        [self.content, self.padding, self.border, self.margin]
    }

    fn validate(&self, previous: u32) -> Result<(), Error> {
        validate_node(self.node)?;
        if self.node <= previous { return Err(Error::InvalidNode); }
        for rect in self.rectangles() { rect.validate()?; }
        Ok(())
    }
}

/// Encode layout in strictly increasing document order.
///
/// ```
/// use web_protocol::{BoxModel, Rect, decode_boxes, encode_boxes};
/// let r = Rect { x: -0.5, y: 2.0, width: 8.25, height: 3.0 };
/// let boxes = [BoxModel { node: 3, content: r, padding: r, border: r, margin: r }];
/// assert_eq!(decode_boxes(&encode_boxes(&boxes)?)?, boxes);
/// # Ok::<(), web_protocol::Error>(())
/// ```
///
/// # Errors
/// Rejects excessive counts, invalid or unordered node numbers and invalid rectangles.
pub fn encode_boxes(boxes: &[BoxModel]) -> Result<Vec<u8>, Error> {
    if boxes.len() >= MAX_NODES { return Err(Error::AttachmentTooLarge); }
    let mut out = Vec::with_capacity(HEADER + boxes.len() * RECORD);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&(boxes.len() as u32).to_le_bytes());
    let mut previous = 0;
    for model in boxes {
        model.validate(previous)?;
        previous = model.node;
        out.extend_from_slice(&model.node.to_le_bytes());
        for rect in model.rectangles() { rect.write(&mut out); }
    }
    Ok(out)
}

/// Decode a sealed layout attachment. The embedder checks element membership
/// against the corresponding document, which the attachment does not carry.
///
/// # Errors
/// Rejects malformed headers, counts and lengths, invalid or unordered node
/// numbers and invalid rectangles. Checks the exact length before allocating.
pub fn decode_boxes(bytes: &[u8]) -> Result<Vec<BoxModel>, Error> {
    let count = record_count(bytes.len())?;
    let mut reader = Reader(bytes);
    if reader.read()? != MAGIC { return Err(Error::InvalidHeader); }
    if reader.number()? != count as u32 { return Err(Error::InvalidBoxes); }
    let mut boxes = Vec::with_capacity(count);
    let mut previous = 0;
    for _ in 0..count {
        let model = BoxModel {
            node: reader.number()?,
            content: Rect::read(&mut reader)?,
            padding: Rect::read(&mut reader)?,
            border: Rect::read(&mut reader)?,
            margin: Rect::read(&mut reader)?,
        };
        model.validate(previous)?;
        previous = model.node;
        boxes.push(model);
    }
    reader.finish()?;
    Ok(boxes)
}

/// Encode one node's viewport-relative rectangles in layout order.
///
/// Hidden elements can return an empty sequence. Each attachment is
/// independent of the document-wide [`encode_boxes`] snapshot.
///
/// ```
/// use web_protocol::{Rect, encode_rects, decode_rects};
/// let rects = [Rect { x: -3.5, y: 1.0, width: 8.0, height: 16.25 }];
/// assert_eq!(decode_rects(&encode_rects(&rects)?)?, rects);
/// # Ok::<(), web_protocol::Error>(())
/// ```
///
/// # Errors
/// Rejects more than [`MAX_RECTS`] fragments or invalid [`Rect`] components.
pub fn encode_rects(rects: &[Rect]) -> Result<Vec<u8>, Error> {
    if rects.len() > MAX_RECTS { return Err(Error::AttachmentTooLarge); }
    let mut out = Vec::with_capacity(HEADER + rects.len() * RECT_BYTES);
    out.extend_from_slice(&RECT_MAGIC);
    out.extend_from_slice(&(rects.len() as u32).to_le_bytes());
    for rect in rects {
        rect.validate()?;
        rect.write(&mut out);
    }
    Ok(out)
}

/// Decode a sealed client or inspector rectangle sequence in layout order.
///
/// Validate the reply and its exact attachment length first. Inspector
/// bounds allow at most one record.
///
/// # Errors
/// Rejects invalid headers, lengths, counts and [`Rect`] components.
/// Checks the complete framing before allocating the output.
pub fn decode_rects(bytes: &[u8]) -> Result<Vec<Rect>, Error> {
    let count = rect_count(bytes.len())?;
    let mut reader = Reader(bytes);
    if reader.read()? != RECT_MAGIC { return Err(Error::InvalidHeader); }
    if reader.number()? != count as u32 { return Err(Error::InvalidBoxes); }
    let mut rects = Vec::with_capacity(count);
    for _ in 0..count {
        let rect = Rect::read(&mut reader)?;
        rect.validate()?;
        rects.push(rect);
    }
    reader.finish()?;
    Ok(rects)
}
