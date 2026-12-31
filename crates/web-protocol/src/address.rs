use crate::{Error, ToPage};

/// History operation requested by the current document. The browser chooses
/// or verifies the target and validates the destination.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NavigationMode {
    /// Append a new entry after the current one.
    Push,
    /// Replace just the current entry.
    Replace,
}

/// Maximum UTF-8 bytes in a serialized document URL, including query and fragment.
/// Allows a percent-escaped HTML data URL with room for the media type.
pub const MAX_ADDRESS: usize = 4 << 20;

impl ToPage {
    /// Borrow the exact script-visible address from a transport-verified sealed attachment.
    /// The browser serializes the URL and retains authority for resource and cookie access.
    ///
    /// ```
    /// use std::num::NonZeroU64;
    /// use web_protocol::{Error, FromPage, ToPage};
    /// let id = NonZeroU64::MIN;
    /// let url = "https://example.org/page?q=1#heading";
    /// let bytes = u32::try_from(url.len()).map_err(|_| Error::AttachmentTooLarge)?;
    /// let request = ToPage::SetAddress { id, bytes };
    /// assert_eq!(request.address_text(url.as_bytes())?, url);
    /// FromPage::AddressSet { id }.validate_reply(&request)?;
    /// # Ok::<(), Error>(())
    /// ```
    ///
    /// # Errors
    /// Rejects other operations, zero or excessive byte counts, mismatched
    /// lengths, invalid UTF-8, control characters and a switch to or from
    /// HTTPS with an attached referrer. Fragment navigation also
    /// requires a nonempty base and a '#' delimiter. Each endpoint checks
    /// the exact base against its own active document. Traversal permits an
    /// unfragmented address but still requires a nonempty base.
    pub fn address_text<'a>(&self, body: &'a [u8]) -> Result<&'a str, Error> {
        if !matches!(self, Self::SetAddress { .. } | Self::SetRelayedAddress { .. }
            | Self::SetAddressWithReferrer { .. } | Self::NavigateFragment { .. } | Self::TraverseFragment { .. }) { return Err(Error::UnexpectedReply); }
        let len = self.attachment_len()?.ok_or(Error::UnexpectedReply)?;
        if body.len() < len { return Err(Error::Truncated); }
        if body.len() > len { return Err(Error::TrailingData); }
        let text = std::str::from_utf8(body).map_err(|_| Error::InvalidUtf8)?;
        if text.chars().any(char::is_control) { return Err(Error::InvalidAddress); }
        if let Self::SetAddressWithReferrer { referrer, .. } = self
            && referrer.starts_with("https://") != text.starts_with("https://")
        {
            return Err(Error::InvalidAddress);
        }
        if matches!(self, Self::SetRelayedAddress { .. }) && !text.starts_with("http://") {
            return Err(Error::InvalidAddress);
        }
        if matches!(self, Self::NavigateFragment { .. }) && !matches!(text.find('#'), Some(1..)) {
            return Err(Error::InvalidAddress);
        }
        if matches!(self, Self::TraverseFragment { .. }) && text.starts_with('#') {
            return Err(Error::InvalidAddress);
        }
        Ok(text)
    }
}
