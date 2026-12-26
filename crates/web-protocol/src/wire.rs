//! Version one starts with VP, version, direction, tag, and a nonzero u64 ID.
//! Integers are little-endian. Commit carries a u32 byte count, u16 path
//! byte count and UTF-8 path. Loaded carries a u32 byte count. Render and
//! Frame carry two u32 dimensions. Failed carries a single reason byte.

use crate::{Error, Failure, FromPage, MAX_PACKET, ToPage};
use std::num::NonZeroU64;

const MAGIC: [u8; 3] = *b"VP\x01";
pub(super) const HEADER: usize = MAGIC.len() + 1 + 1 + 8;

#[derive(Clone, Copy)]
#[repr(u8)]
enum Direction { To = 1, From = 2 }

const COMMIT: u8 = 1;
const RENDER: u8 = 2;
const STOP: u8 = 3;

const LOADED: u8 = 1;
const FRAME: u8 = 2;
const FAILED: u8 = 3;
const STOPPED: u8 = 4;

fn header(direction: Direction, tag: u8, id: NonZeroU64, payload: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + payload);
    out.extend_from_slice(&MAGIC);
    out.push(direction as u8);
    out.push(tag);
    out.extend_from_slice(&id.get().to_le_bytes());
    out
}

fn dimensions(direction: Direction, tag: u8, id: NonZeroU64, width: u32, height: u32) -> Vec<u8> {
    let mut out = header(direction, tag, id, 8);
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn read<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let (field, rest) = self.0.split_first_chunk().ok_or(Error::Truncated)?;
        self.0 = rest;
        Ok(*field)
    }

    fn byte(&mut self) -> Result<u8, Error> { self.read().map(u8::from_le_bytes) }

    fn number(&mut self) -> Result<u32, Error> { self.read().map(u32::from_le_bytes) }

    fn header(&mut self, direction: Direction) -> Result<(u8, NonZeroU64), Error> {
        if self.0.len() > MAX_PACKET { return Err(Error::PacketTooLarge); }
        if self.read()? != MAGIC { return Err(Error::InvalidHeader); }
        if self.byte()? != direction as u8 { return Err(Error::WrongDirection); }
        let tag = self.byte()?;
        let id = NonZeroU64::new(u64::from_le_bytes(self.read()?)).ok_or(Error::ZeroId)?;
        Ok((tag, id))
    }

    fn finish(self) -> Result<(), Error> {
        if self.0.is_empty() { Ok(()) } else { Err(Error::TrailingData) }
    }
}

impl ToPage {
    /// Encode one complete request without its attachment.
    ///
    /// # Errors
    /// Returns the validation errors of [Self::attachment_len].
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        self.attachment_len()?;
        Ok(match self {
            Self::Commit { id, path, bytes } => {
                let len = u16::try_from(path.len()).map_err(|_| Error::InvalidPath)?;
                let mut out = header(Direction::To, COMMIT, *id, 6 + path.len());
                out.extend_from_slice(&bytes.to_le_bytes());
                out.extend_from_slice(&len.to_le_bytes());
                out.extend_from_slice(path.as_bytes());
                out
            }
            Self::Render { id, width, height } => dimensions(Direction::To, RENDER, *id, *width, *height),
            Self::Stop { id } => header(Direction::To, STOP, *id, 0),
        })
    }

    /// Decode and validate exactly one browser request.
    ///
    /// # Errors
    /// Rejects malformed packets, other directions, unknown tags and invalid fields.
    pub fn decode(packet: &[u8]) -> Result<Self, Error> {
        let mut reader = Reader(packet);
        let (tag, id) = reader.header(Direction::To)?;
        let request = match tag {
            COMMIT => {
                let bytes = reader.number()?;
                let len = usize::from(u16::from_le_bytes(reader.read()?));
                let (path, rest) = reader.0.split_at_checked(len).ok_or(Error::Truncated)?;
                reader.0 = rest;
                let path = std::str::from_utf8(path).map_err(|_| Error::InvalidUtf8)?;
                Self::Commit { id, path: path.into(), bytes }
            }
            RENDER => Self::Render { id, width: reader.number()?, height: reader.number()? },
            STOP => Self::Stop { id },
            _ => return Err(Error::UnknownTag(tag)),
        };
        reader.finish()?;
        request.attachment_len()?;
        Ok(request)
    }
}

impl FromPage {
    /// Encode one complete reply without its attachment.
    ///
    /// # Errors
    /// Returns the validation errors of [Self::attachment_len].
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        self.attachment_len()?;
        Ok(match *self {
            Self::Loaded { id, bytes } => {
                let mut out = header(Direction::From, LOADED, id, 4);
                out.extend_from_slice(&bytes.to_le_bytes());
                out
            }
            Self::Frame { id, width, height } => dimensions(Direction::From, FRAME, id, width, height),
            Self::Failed { id, reason } => {
                let mut out = header(Direction::From, FAILED, id, 1);
                out.push(match reason {
                    Failure::Unsupported => 1,
                    Failure::Resource => 2,
                    Failure::Limit => 3,
                    Failure::Internal => 4,
                });
                out
            }
            Self::Stopped { id } => header(Direction::From, STOPPED, id, 0),
        })
    }

    /// Decode and validate exactly one page reply. Call [Self::validate_reply]
    /// before accepting it for an outstanding request.
    ///
    /// # Errors
    /// Rejects malformed packets, other directions, unknown codes and invalid fields.
    pub fn decode(packet: &[u8]) -> Result<Self, Error> {
        let mut reader = Reader(packet);
        let (tag, id) = reader.header(Direction::From)?;
        let reply = match tag {
            LOADED => Self::Loaded { id, bytes: reader.number()? },
            FRAME => Self::Frame { id, width: reader.number()?, height: reader.number()? },
            FAILED => {
                let reason = match reader.byte()? {
                    1 => Failure::Unsupported,
                    2 => Failure::Resource,
                    3 => Failure::Limit,
                    4 => Failure::Internal,
                    code => return Err(Error::UnknownFailure(code)),
                };
                Self::Failed { id, reason }
            }
            STOPPED => Self::Stopped { id },
            _ => return Err(Error::UnknownTag(tag)),
        };
        reader.finish()?;
        reply.attachment_len()?;
        Ok(reply)
    }
}
