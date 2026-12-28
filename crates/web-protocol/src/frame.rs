//! One direct child of a different origin. The browser binds the two processes
//! for the lifetime of their documents. Neither endpoint chooses a sender ID,
//! an origin for a message or the destination process.

use crate::Error;

/// Maximum size of one inline frame message.
pub const MAX_FRAME_MESSAGE: usize = 4096;

pub(crate) const MAX_FRAME_AXIS: u32 = 8192;

/// A scale-one content box small enough for the software child surface.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrameViewport {
    width: u32,
    height: u32,
}

impl FrameViewport {
    /// Apply the local child's axis limits and the shared pixel budget.
    ///
    /// # Errors
    /// Returns [`Error::InvalidDimensions`] for an empty viewport, an axis
    /// above 8192 pixels or an area above the shared pixel limit.
    pub fn new(width: u32, height: u32) -> Result<Self, Error> {
        if width > MAX_FRAME_AXIS || height > MAX_FRAME_AXIS { return Err(Error::InvalidDimensions); }
        crate::frame_bytes(width, height)?;
        Ok(Self { width, height })
    }

    /// Whether the point lies inside the active child surface.
    pub fn contains(self, x: u32, y: u32) -> bool { x < self.width && y < self.height }

    /// Content width in CSS pixels.
    pub fn width(self) -> u32 { self.width }

    /// Content height in CSS pixels.
    pub fn height(self) -> u32 { self.height }
}

/// A parent's premultiplied RGBA image with one opening for a remote
/// child. The opening follows the parent's clip and paint order. Only
/// the browser may fill it, using the viewport of the actual child.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrameLayer {
    /// Width of the parent image.
    pub width: u32,
    /// Height of the parent image.
    pub height: u32,
    /// Child content origin in the parent image. It may be clipped.
    pub left: i32,
    /// Vertical child content origin in the parent image.
    pub top: i32,
}

impl FrameLayer {
    pub(super) fn bytes(self) -> Result<usize, Error> {
        let bytes = crate::frame_bytes(self.width, self.height)?;
        if self.left <= -8192 || self.left >= self.width as i32 || self.top <= -8192 || self.top >= self.height as i32 {
            return Err(Error::InvalidFrame);
        }
        Ok(bytes)
    }

    /// Place one opaque child behind its parent without sending pixels to
    /// the parent process. Discard the image on error.
    ///
    /// # Errors
    /// Reject invalid dimensions, mismatched lengths or offsets that leave
    /// no overlap. Reject a translucent child, non-premultiplied channels
    /// or transparency outside the child's current viewport.
    pub fn compose(self, parent: &mut [u8], viewport: FrameViewport, child: &[u8]) -> Result<(), Error> {
        if child.len() != crate::frame_bytes(viewport.width, viewport.height)? || !child.chunks_exact(4).all(|pixel| pixel[3] == 255) {
            return Err(Error::InvalidChildImage);
        }
        if parent.len() != self.bytes()? || self.left <= -(viewport.width as i32) || self.top <= -(viewport.height as i32) {
            return Err(Error::InvalidFrame);
        }
        for (index, pixel) in parent.chunks_exact_mut(4).enumerate() {
            let alpha = pixel[3];
            if alpha == 255 { continue; }
            let x = (index % self.width as usize) as i32 - self.left;
            let y = (index / self.width as usize) as i32 - self.top;
            if x < 0 || y < 0 || x >= viewport.width as i32 || y >= viewport.height as i32 {
                return Err(Error::InvalidFrame);
            }
            let start = (y as usize * viewport.width as usize + x as usize) * 4;
            for (fg, &bg) in pixel[..3].iter_mut().zip(&child[start..]) {
                if *fg > alpha { return Err(Error::InvalidFrame); }
                let under = (u16::from(bg) * u16::from(255 - alpha) + 127) / 255;
                *fg += under as u8;
            }
            pixel[3] = 255;
        }
        Ok(())
    }
}

/// Request from a document to its browser.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FrameAction {
    /// Start a new child in a separate process. The browser checks the URL.
    Open { address: String, viewport: FrameViewport },
    /// The parent detached the child.
    Remove,
    /// Reload the current child's document at its existing address.
    Reload,
    /// Send a message to the other document in this pair.
    Post(FrameMessage),
}

/// Delivery by the browser to a document in the pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FrameEvent {
    /// Release the parent's frame load delay after the child commits.
    Loaded,
    /// Fire the isolated child’s prompt-free beforeunload event before departure.
    BeforeUnload,
    /// Dispatch one posted message using the receiver's view of its peer.
    Post(FrameMessage),
}

/// A checked subset of the pinned LibWeb structured serialization IPC format.
/// This excludes references, transferables, handles and shared state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrameMessage(Box<[u8]>);

impl FrameMessage {
    /// Accept a single scalar, ordinary record or dense array, with bounded
    /// nesting and property count.
    ///
    /// # Errors
    /// Returns [`Error::InvalidFrame`] for malformed or unsupported values,
    /// an exceeded byte, depth or property limit, or trailing data.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_FRAME_MESSAGE { return Err(Error::InvalidFrame); }
        let mut record = Record { bytes, remaining: 128 };
        record.value(0)?;
        if !record.bytes.is_empty() { return Err(Error::InvalidFrame); }
        Ok(Self(bytes.into()))
    }

    /// Lend the original validated record to the receiving engine.
    pub fn bytes(&self) -> &[u8] { &self.0 }
}

struct Record<'a> {
    bytes: &'a [u8],
    remaining: u8,
}

impl<'a> Record<'a> {
    fn read<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let (bytes, rest) = self.bytes.split_first_chunk().ok_or(Error::InvalidFrame)?;
        self.bytes = rest;
        Ok(*bytes)
    }

    fn string(&mut self) -> Result<(bool, &'a [u8]), Error> {
        let width = match self.read()? {
            [0] => 2,
            [1] => 1,
            _ => return Err(Error::InvalidFrame),
        };
        let units = u32::from_ne_bytes(self.read()?) as usize;
        let length = units.checked_mul(width).ok_or(Error::InvalidFrame)?;
        let (bytes, rest) = self.bytes.split_at_checked(length).ok_or(Error::InvalidFrame)?;
        self.bytes = rest;
        Ok((width == 1, bytes))
    }

    fn key(&mut self) -> Result<Vec<u16>, Error> {
        let (latin1, bytes) = self.string()?;
        Ok(if latin1 {
            bytes.iter().copied().map(u16::from).collect()
        } else {
            bytes.chunks_exact(2).map(|pair| u16::from_ne_bytes([pair[0], pair[1]])).collect()
        })
    }

    // Tag numbers and field order are fixed by LibWeb's serialization_tag.rs,
    // structured_serialize/mod.rs and LibWebCommon's serialization_records.rs.
    fn value(&mut self, depth: u8) -> Result<(), Error> {
        if depth > 16 { return Err(Error::InvalidFrame); }
        self.remaining = self.remaining.checked_sub(1).ok_or(Error::InvalidFrame)?;
        match self.read()? {
            [1 | 2] => {}
            [3] if matches!(self.read()?, [0 | 1]) => {}
            [4] if f64::from_ne_bytes(self.read()?).is_finite() => {}
            [5] => { self.string()?; }
            [25] => { self.read::<4>()?; }
            [15] => {
                let length = u64::from_ne_bytes(self.read()?);
                if length > u64::from(self.remaining) { return Err(Error::InvalidFrame); }
                for index in 0..length {
                    self.value(depth + 1)?;
                    if !self.key()?.into_iter().eq(index.to_string().encode_utf16()) {
                        return Err(Error::InvalidFrame);
                    }
                }
                if self.read()? != [0xff] { return Err(Error::InvalidFrame); }
            }
            [17] => {
                let mut keys = Vec::new();
                while self.bytes.first() != Some(&0xff) {
                    self.value(depth + 1)?;
                    let key = self.key()?;
                    if keys.contains(&key) { return Err(Error::InvalidFrame); }
                    keys.push(key);
                }
                self.read::<1>()?;
            }
            _ => return Err(Error::InvalidFrame),
        }
        Ok(())
    }
}
