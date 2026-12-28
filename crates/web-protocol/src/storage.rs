//! Nested exchanges with separate web and extension storage areas.

use std::num::NonZeroU32;

use crate::{Error, FromPage, ToPage, Utf16};

/// Maximum bytes of UTF-16LE text in one sealed storage attachment.
pub const MAX_STORAGE_BYTES: usize = 10 << 20;
/// Maximum number of keys the browser may report for one storage area.
pub const MAX_STORAGE_KEYS: u32 = 16_384;

/// A localStorage operation. The browser selects the profile and origin
/// from the pending turn, checks access and owns key order and quotas.
///
/// Get, Set and Remove require one sealed [`Utf16::Storage`] attachment even
/// for empty strings. Set concatenates the key and value without separators.
/// Each byte count and their sum must fit [`MAX_STORAGE_BYTES`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StorageRequest {
    /// Read the key count, also checking access for the localStorage getter.
    Length,
    /// Look up a zero-based position in the host's key order.
    Key { index: u32 },
    /// Look up the supplied key.
    Get { key_bytes: u32 },
    /// Replace or insert the supplied key and value atomically.
    Set { key_bytes: u32, value_bytes: u32 },
    /// Remove the supplied key if present.
    Remove { key_bytes: u32 },
    /// Remove all entries in this storage area.
    Clear,
}

/// A single storage result. The browser enforces per-turn budgets
/// independently of attachment bounds and storage capacity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StorageResult {
    /// Count of keys, at most [`MAX_STORAGE_KEYS`].
    Length(u32),
    /// One sealed [`Utf16::Storage`] attachment, even for an empty string.
    Text { bytes: u32 },
    /// No key at that index or no value for that key.
    Missing,
    /// Successful Set, Remove or Clear.
    Done,
    /// Access denied for this document.
    Denied,
    /// Set exceeded storage quota and left the previous contents intact.
    Quota,
    /// An operation or resource budget was exhausted.
    Limit,
    /// The host failed to complete the operation.
    Internal,
}

impl StorageRequest {
    pub(super) fn attachment_len(self) -> Result<Option<usize>, Error> {
        match self {
            Self::Length | Self::Key { .. } | Self::Clear => Ok(None),
            Self::Get { key_bytes } | Self::Remove { key_bytes } => Utf16::Storage.attachment(key_bytes),
            Self::Set { key_bytes, value_bytes } => {
                let bytes = key_bytes.checked_add(value_bytes).ok_or(Error::AttachmentTooLarge)?;
                Utf16::Storage.attachment(key_bytes)?;
                Utf16::Storage.attachment(value_bytes)?;
                Utf16::Storage.attachment(bytes)
            }
        }
    }
}

impl StorageResult {
    pub(super) fn attachment_len(self) -> Result<Option<usize>, Error> {
        match self {
            Self::Length(count) if count > MAX_STORAGE_KEYS => Err(Error::InvalidStorageLength),
            Self::Text { bytes } => Utf16::Storage.attachment(bytes),
            Self::Length(_) | Self::Missing | Self::Done | Self::Denied
            | Self::Quota | Self::Limit | Self::Internal => Ok(None),
        }
    }

    fn answers(self, request: StorageRequest) -> bool {
        use StorageRequest::{Clear, Get, Key, Remove, Set};
        match self {
            Self::Length(_) => request == StorageRequest::Length,
            Self::Text { .. } => matches!(request, Get { .. } | Key { index: 0..MAX_STORAGE_KEYS }),
            Self::Missing => matches!(request, Key { .. } | Get { .. }),
            Self::Done => matches!(request, Set { .. } | Remove { .. } | Clear),
            Self::Quota => matches!(request, Set { .. }),
            Self::Denied | Self::Limit | Self::Internal => true,
        }
    }
}

impl FromPage {
    /// Check a storage request against the pending script turn.
    ///
    /// Start the storage serial at one per parent, independent of cookies
    /// and fetches. Advance without wrapping after each exchange. Reject
    /// interleaved operations until the host sends the corresponding result.
    ///
    /// ```
    /// use std::num::{NonZeroU32, NonZeroU64};
    /// use web_protocol::{FromPage, StorageRequest, StorageResult, ToPage, Utf16};
    /// let id = NonZeroU64::MIN;
    /// let serial = NonZeroU32::MIN;
    /// let parent = ToPage::Execute { id, bytes: 32 };
    /// let request = StorageRequest::Set { key_bytes: 2, value_bytes: 2 };
    /// let pending = FromPage::LocalStorage { id, serial, request };
    /// pending.validate_storage(&parent, serial)?;
    /// let body = Utf16::Storage.encode(&[0xd800, 0xdc00])?;
    /// assert_eq!(pending.attachment_len()?, Some(body.len()));
    /// let reply = ToPage::StorageResult { id, serial, result: StorageResult::Done };
    /// reply.validate_storage_reply(&pending)?;
    /// # Ok::<(), web_protocol::Error>(())
    /// ```
    ///
    /// # Errors
    /// Rejects invalid fields, unrelated operations, non-script parents,
    /// mismatched IDs and unexpected serials.
    pub fn validate_storage(&self, parent: &ToPage, expected_serial: NonZeroU32) -> Result<(), Error> {
        parent.attachment_len()?;
        self.attachment_len()?;
        match self {
            Self::LocalStorage { id, serial, .. } | Self::ReadExtensionSetting { id, serial, .. }
            | Self::WriteExtensionSettings { id, serial, .. }
            | Self::QueryActiveTab { id, serial } | Self::OpenExtensionOptions { id, serial }
                if parent.can_run_script() && *id == parent.id() && *serial == expected_serial => Ok(()),
            _ => Err(Error::UnexpectedReply),
        }
    }
}

impl ToPage {
    /// Match a storage result against the page's pending request.
    ///
    /// Consume the pending request exactly once, including on failure.
    /// The outer script turn stays pending until its own terminal reply.
    ///
    /// # Errors
    /// Rejects invalid messages, mismatched parent IDs or serials and
    /// results incompatible with the requested operation.
    pub fn validate_storage_reply(&self, pending: &FromPage) -> Result<(), Error> {
        self.attachment_len()?;
        pending.attachment_len()?;
        use StorageResult::{Denied, Done, Internal, Limit, Missing, Quota, Text};
        let Self::StorageResult { id, serial, result } = self else { return Err(Error::UnexpectedReply); };
        let (expected, accepted) = match pending {
            FromPage::LocalStorage { serial, request, .. } => (serial, result.answers(*request)),
            FromPage::ReadExtensionSetting { serial, .. } => (serial, matches!(result, Text { .. } | Missing | Denied | Limit | Internal)),
            FromPage::WriteExtensionSettings { serial, .. } => (serial, matches!(result, Done | Quota | Denied | Limit | Internal)),
            FromPage::QueryActiveTab { serial, .. } => (serial, matches!(result, Text { .. } | Denied | Limit | Internal)),
            FromPage::OpenExtensionOptions { serial, .. } => (serial, matches!(result, Done | Denied | Limit | Internal)),
            _ => return Err(Error::UnexpectedReply),
        };
        if *id != pending.id() || serial != expected || !accepted { return Err(Error::UnexpectedReply); }
        Ok(())
    }
}
