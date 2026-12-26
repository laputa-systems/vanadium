//! Synchronous document cookie exchanges nested in script turns.

use crate::{Error, FromPage, ToPage};
use std::fmt;
use std::num::NonZeroU32;

/// Maximum UTF-8 bytes in a single sealed cookie value or assignment.
pub const MAX_COOKIE: usize = 64 * 1024;

/// Failure of a nested cookie operation, independent of individual cookie visibility.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CookieFailure {
    /// The current document cannot access cookies.
    Denied,
    /// The value or the operation exceeded a browser limit.
    Limit,
}

impl fmt::Display for CookieFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Denied => "document cookie access denied",
            Self::Limit => "document cookie limit exceeded",
        })
    }
}

fn text(expected: Option<usize>, body: &[u8]) -> Result<&str, Error> {
    let len = expected.ok_or(Error::UnexpectedReply)?;
    if body.len() < len { return Err(Error::Truncated); }
    if body.len() > len { return Err(Error::TrailingData); }
    std::str::from_utf8(body).map_err(|_| Error::InvalidUtf8)
}

impl FromPage {
    /// Check a cookie request against the pending script turn and next cookie serial.
    ///
    /// The browser owns the document's authority. It starts at serial one for
    /// each parent, advances without wrapping after each exchange and tracks
    /// parser fetch serials independently. No operation may interleave while
    /// a cookie request is pending.
    ///
    /// ```
    /// use std::num::{NonZeroU32, NonZeroU64};
    /// use web_protocol::{FromPage, ToPage};
    /// let id = NonZeroU64::MIN;
    /// let parent = ToPage::Execute { id, bytes: 32 };
    /// let serial = NonZeroU32::MIN;
    /// let read = FromPage::ReadCookie { id, serial };
    /// read.validate_cookie(&parent, serial)?;
    /// let value = ToPage::CookieValue { id, serial, bytes: 0 };
    /// value.validate_cookie_reply(&read)?;
    /// assert_eq!(value.cookie_text(b"")?, "");
    /// # Ok::<(), web_protocol::Error>(())
    /// ```
    ///
    /// # Errors
    /// Rejects invalid messages, parents that cannot run page code, unrelated
    /// operations, mismatched parent IDs and unexpected serials.
    pub fn validate_cookie(&self, parent: &ToPage, expected_serial: NonZeroU32) -> Result<(), Error> {
        parent.attachment_len()?;
        self.attachment_len()?;
        if !matches!(parent, ToPage::Commit { .. } | ToPage::Execute { .. } | ToPage::Evaluate { .. }
            | ToPage::Mouse { .. } | ToPage::Wheel { .. } | ToPage::Response { .. } | ToPage::NetworkError { .. }) {
            return Err(Error::UnexpectedReply);
        }
        match self {
            Self::ReadCookie { id, serial } | Self::WriteCookie { id, serial, .. }
                if *id == parent.id() && *serial == expected_serial => Ok(()),
            _ => Err(Error::UnexpectedReply),
        }
    }

    /// Borrow the UTF-8 assignment from a transport-verified sealed write attachment.
    ///
    /// # Errors
    /// Rejects other operations, oversized values, mismatched lengths and invalid UTF-8.
    pub fn cookie_text<'a>(&self, body: &'a [u8]) -> Result<&'a str, Error> {
        if !matches!(self, Self::WriteCookie { .. }) { return Err(Error::UnexpectedReply); }
        text(self.attachment_len()?, body)
    }
}

impl ToPage {
    /// Match a browser cookie response to the page's single pending request.
    ///
    /// Consume the pending request once, including on failure. The outer
    /// script turn remains pending until its own terminal reply.
    ///
    /// # Errors
    /// Rejects invalid fields, unrelated operations, write acknowledgements
    /// for reads, values for writes and mismatched IDs or serials.
    pub fn validate_cookie_reply(&self, pending: &FromPage) -> Result<(), Error> {
        self.attachment_len()?;
        pending.attachment_len()?;
        if self.id() != pending.id() { return Err(Error::UnexpectedReply); }
        match (self, pending) {
            (Self::CookieValue { serial, .. }, FromPage::ReadCookie { serial: expected, .. })
            | (Self::CookieWritten { serial, .. }, FromPage::WriteCookie { serial: expected, .. })
            | (Self::CookieFailed { serial, .. }, FromPage::ReadCookie { serial: expected, .. }
                | FromPage::WriteCookie { serial: expected, .. })
                if serial == expected => Ok(()),
            _ => Err(Error::UnexpectedReply),
        }
    }

    /// Borrow the UTF-8 value from a transport-verified sealed read attachment.
    ///
    /// # Errors
    /// Rejects other operations, oversized values, mismatched lengths and invalid UTF-8.
    pub fn cookie_text<'a>(&self, body: &'a [u8]) -> Result<&'a str, Error> {
        if !matches!(self, Self::CookieValue { .. }) { return Err(Error::UnexpectedReply); }
        text(self.attachment_len()?, body)
    }
}
