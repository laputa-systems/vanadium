//! Browser-mediated WebSocket actions and events. The embedder tracks the
//! active serial and the opening, open and closing states for each document.

use crate::Error;

/// Inclusive limit for an inline text or binary message, in bytes.
pub const MAX_SOCKET_MESSAGE: usize = 4096;

/// A close with an explicit wire status. No payload is represented by None.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SocketClose {
    /// Status code, excluding synthetic close codes such as 1005 and 1006.
    pub code: u16,
    /// At most 123 bytes of UTF-8.
    pub reason: String,
}

/// A page request on a single socket. The browser resolves the opening
/// reference against the committed HTTP(S) document and owns the connection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SocketAction {
    /// A same-origin absolute path with optional query, without a fragment.
    Open(String),
    /// A whole UTF-8 message.
    Text(String),
    /// A whole binary message.
    Binary(Vec<u8>),
    /// Send a close frame. Scripts may supply 1000 or an application status.
    Close(Option<SocketClose>),
    /// Stop a pending handshake or discard a terminated connection.
    Abort,
}

/// The browser delivers one event at a time to a live socket.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SocketEvent {
    /// The worker validated the HTTP upgrade.
    Opened,
    /// A complete outgoing message was written, including zero-byte messages.
    Sent(u32),
    /// A whole UTF-8 message.
    Text(String),
    /// A whole binary message.
    Binary(Vec<u8>),
    /// The peer completed the closing handshake.
    Closed(Option<SocketClose>),
    /// The socket ended without a clean closing handshake.
    Failed,
}

fn check_size(size: usize) -> Result<(), Error> {
    if size > MAX_SOCKET_MESSAGE { Err(Error::InvalidSocket) } else { Ok(()) }
}

impl SocketClose {
    fn check(&self) -> Result<(), Error> {
        if self.reason.len() > 123 || !matches!(self.code, 1000..=1003 | 1007..=1013 | 3000..=4999) {
            return Err(Error::InvalidSocket);
        }
        Ok(())
    }
}

impl SocketAction {
    pub(super) fn check(&self) -> Result<(), Error> {
        match self {
            Self::Open(reference) => crate::validate_relative_url(reference),
            Self::Text(text) => check_size(text.len()),
            Self::Binary(bytes) => check_size(bytes.len()),
            Self::Close(Some(close)) if !matches!(close.code, 1000 | 3000..=4999) => Err(Error::InvalidSocket),
            Self::Close(Some(close)) => close.check(),
            Self::Close(None) | Self::Abort => Ok(()),
        }
    }
}

impl SocketEvent {
    pub(super) fn check(&self) -> Result<(), Error> {
        match self {
            Self::Sent(bytes) => check_size(*bytes as usize),
            Self::Text(text) => check_size(text.len()),
            Self::Binary(bytes) => check_size(bytes.len()),
            Self::Closed(Some(close)) => close.check(),
            Self::Closed(None) | Self::Opened | Self::Failed => Ok(()),
        }
    }
}
