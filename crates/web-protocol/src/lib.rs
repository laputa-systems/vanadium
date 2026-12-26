//! Page lifecycle messages on a one-packet-per-message transport.
//!
//! The transport must reject truncated packets and unexpected ancillary data.
//! An attachment length of `Some(n)` requires exactly one sealed attachment
//! of that size, including when n is zero. The transport verifies the seals,
//! length and contents separately. No handles or attachment bytes occur here.
//! The browser retains outstanding requests and consumes each exactly once.
//!
//! ```
//! use std::num::NonZeroU64;
//! use web_protocol::{FromPage, ToPage};
//!
//! let request = ToPage::Render { id: NonZeroU64::MIN, width: 800, height: 600 };
//! let received = ToPage::decode(&request.encode()?)?;
//! let reply = FromPage::Frame { id: received.id(), width: 800, height: 600 };
//! let decoded = FromPage::decode(&reply.encode()?)?;
//! decoded.validate_reply(&request)?;
//! assert_eq!(decoded.attachment_len()?, Some(1_920_000));
//! # Ok::<(), web_protocol::Error>(())
//! ```

mod wire;

use std::fmt;
use std::num::NonZeroU64;

/// Maximum UTF-8 length of a decoded, origin-relative document path.
pub const MAX_PATH: usize = 4096;
/// Maximum HTML attachment size in bytes.
pub const MAX_HTML: usize = 1 << 20;
/// Maximum serialized DOM attachment size in bytes.
pub const MAX_DOM: usize = 8 << 20;
/// Maximum area of a frame at scale one.
pub const MAX_PIXELS: usize = 2_097_152;
/// Largest packet, including its header and excluding sealed attachments.
pub const MAX_PACKET: usize = wire::HEADER + 4 + 2 + MAX_PATH;

/// An invalid packet, locally constructed message or request/reply pairing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    PacketTooLarge,
    Truncated,
    TrailingData,
    InvalidHeader,
    WrongDirection,
    UnknownTag(u8),
    ZeroId,
    InvalidUtf8,
    InvalidPath,
    AttachmentTooLarge,
    InvalidDimensions,
    UnknownFailure(u8),
    UnexpectedReply,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::PacketTooLarge => "page packet exceeds the size limit",
            Self::Truncated => "truncated page packet",
            Self::TrailingData => "trailing data in page packet",
            Self::InvalidHeader => "invalid page protocol magic or version",
            Self::WrongDirection => "incorrect page message direction",
            Self::UnknownTag(tag) => return write!(f, "unknown page message tag {tag}"),
            Self::ZeroId => "zero request identifier",
            Self::InvalidUtf8 => "invalid UTF-8 in document path",
            Self::InvalidPath => "invalid origin-relative document path",
            Self::AttachmentTooLarge => "page attachment exceeds the size limit",
            Self::InvalidDimensions => "empty or oversized frame",
            Self::UnknownFailure(code) => return write!(f, "unknown page failure code {code}"),
            Self::UnexpectedReply => "page reply does not match its request",
        })
    }
}

impl std::error::Error for Error {}

/// A valid terminal answer reporting an unsuccessful commit or render.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Unsupported,
    Resource,
    Limit,
    Internal,
}

/// Browser requests. Each identifier names one outstanding operation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ToPage {
    /// One sealed HTML attachment. The UTF-8 path begins with a single slash.
    /// Control characters, backslashes, query and fragment delimiters, empty
    /// interior segments and dot segments are invalid. A final slash is allowed.
    /// Percent characters are literal. The receiver must not decode it again.
    Commit { id: NonZeroU64, path: String, bytes: u32 },
    /// Request a viewport in CSS pixels at scale one.
    Render { id: NonZeroU64, width: u32, height: u32 },
    /// Stop the page and acknowledge with [FromPage::Stopped].
    Stop { id: NonZeroU64 },
}

/// Terminal replies. Failure and stop carry no attachments.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FromPage {
    /// One sealed UTF-8 HTML serialization of the document.
    Loaded { id: NonZeroU64, bytes: u32 },
    /// One sealed row-major RGBA image, four bytes per pixel.
    Frame { id: NonZeroU64, width: u32, height: u32 },
    /// The operation failed with a closed reason code.
    Failed { id: NonZeroU64, reason: Failure },
    /// The page has stopped.
    Stopped { id: NonZeroU64 },
}

fn attachment(bytes: u32, max: usize) -> Result<Option<usize>, Error> {
    let len = usize::try_from(bytes).map_err(|_| Error::AttachmentTooLarge)?;
    if len > max { return Err(Error::AttachmentTooLarge); }
    Ok(Some(len))
}

fn frame_bytes(width: u32, height: u32) -> Result<usize, Error> {
    let area = u64::from(width) * u64::from(height);
    if area == 0 || area > MAX_PIXELS as u64 { return Err(Error::InvalidDimensions); }
    usize::try_from(area * 4).map_err(|_| Error::InvalidDimensions)
}

fn validate_path(path: &str) -> Result<(), Error> {
    if path.len() > MAX_PATH || !path.starts_with('/') || path.contains("//")
        || path.contains(['\\', '?', '#']) || path.chars().any(char::is_control)
        || path.split('/').any(|part| matches!(part, "." | "..")) {
        return Err(Error::InvalidPath);
    }
    Ok(())
}

impl ToPage {
    /// Return the request identifier.
    pub fn id(&self) -> NonZeroU64 {
        match self {
            Self::Commit { id, .. } | Self::Render { id, .. } | Self::Stop { id } => *id,
        }
    }

    /// Validate the request and report its required attachment, if any.
    ///
    /// # Errors
    /// Rejects invalid paths, oversized HTML and invalid frame dimensions.
    pub fn attachment_len(&self) -> Result<Option<usize>, Error> {
        match self {
            Self::Commit { path, bytes, .. } => {
                validate_path(path)?;
                attachment(*bytes, MAX_HTML)
            }
            Self::Render { width, height, .. } => {
                frame_bytes(*width, *height)?;
                Ok(None)
            }
            Self::Stop { .. } => Ok(None),
        }
    }
}

impl FromPage {
    /// Return the identifier of the request this answers.
    pub fn id(&self) -> NonZeroU64 {
        match self {
            Self::Loaded { id, .. } | Self::Frame { id, .. } | Self::Failed { id, .. } | Self::Stopped { id } => *id,
        }
    }

    /// Validate the reply and report its required attachment, if any.
    ///
    /// # Errors
    /// Rejects oversized DOM attachments and invalid frame dimensions.
    pub fn attachment_len(&self) -> Result<Option<usize>, Error> {
        match self {
            Self::Loaded { bytes, .. } => attachment(*bytes, MAX_DOM),
            Self::Frame { width, height, .. } => frame_bytes(*width, *height).map(Some),
            Self::Failed { .. } | Self::Stopped { .. } => Ok(None),
        }
    }

    /// Check this reply against the browser's retained request.
    ///
    /// # Errors
    /// Rejects invalid messages and mismatched identifiers, operations or dimensions.
    pub fn validate_reply(&self, request: &ToPage) -> Result<(), Error> {
        request.attachment_len()?;
        self.attachment_len()?;
        if request.id() != self.id() { return Err(Error::UnexpectedReply); }
        match (request, self) {
            (ToPage::Commit { .. }, Self::Loaded { .. } | Self::Failed { .. })
            | (ToPage::Render { .. }, Self::Failed { .. })
            | (ToPage::Stop { .. }, Self::Stopped { .. }) => Ok(()),
            (ToPage::Render { width, height, .. }, Self::Frame { width: w, height: h, .. })
                if width == w && height == h => Ok(()),
            _ => Err(Error::UnexpectedReply),
        }
    }
}

#[cfg(test)]
mod tests;
