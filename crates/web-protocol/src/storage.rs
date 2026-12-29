//! Nested exchanges for storage and Web Locks.

use std::num::NonZeroU32;

use crate::{Error, FromPage, ToPage, Utf16};

/// How the browser should handle conflicts with earlier requests.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LockMode {
    /// Wait for all earlier holders.
    Exclusive,
    /// Join other readers in queue order.
    Shared,
    /// Return missing rather than queue for exclusive use.
    TryExclusive,
    /// Return missing rather than queue for shared use.
    TryShared,
    /// Displace current holders and take the exclusive lock.
    Steal,
}

/// An operation on the caller's lock manager. The browser owns the
/// partition and scopes each request number to this renderer. Client IDs
/// are labels for introspection and retirement within that renderer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LockCommand {
    /// One UTF-16LE attachment, name followed by client label.
    Acquire { number: NonZeroU32, mode: LockMode, name_bytes: u32, client_bytes: u32 },
    /// Remove a queued request. A grant already in flight takes precedence.
    Abort(NonZeroU32),
    /// Release a held lock. An already stolen lock has no effect.
    Release(NonZeroU32),
    /// Discard this client's held and pending locks before document teardown.
    Retire { client_bytes: u32 },
    /// Snapshot this partition's held and pending entries.
    Query,
}

/// Notification for a request the browser previously accepted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LockNotice {
    /// The agent can run the callback.
    Grant(NonZeroU32),
    /// Another request displaced this lock.
    Stolen(NonZeroU32),
}

impl LockCommand {
    pub(super) fn attachment_len(self) -> Result<Option<usize>, Error> {
        match self {
            Self::Acquire { name_bytes, client_bytes, .. } => {
                if name_bytes > 4096 || client_bytes > 256 { return Err(Error::AttachmentTooLarge); }
                text_pair(name_bytes, client_bytes)
            }
            Self::Retire { client_bytes } => {
                if client_bytes > 256 { return Err(Error::AttachmentTooLarge); }
                Utf16::Storage.attachment(client_bytes)
            }
            Self::Abort(_) | Self::Release(_) | Self::Query => Ok(None),
        }
    }

    fn accepts(self, result: StorageResult) -> bool {
        use StorageResult::{Denied, Done, Internal, Limit, Missing, Text};
        match result {
            Denied | Limit | Internal => true,
            Text { .. } => self == Self::Query,
            Done => self != Self::Query,
            Missing => matches!(self, Self::Abort(_) | Self::Acquire { mode: LockMode::TryExclusive | LockMode::TryShared, .. }),
            _ => false,
        }
    }
}

/// Maximum bytes of UTF-16LE text in one sealed storage attachment.
pub const MAX_STORAGE_BYTES: usize = 10 << 20;
/// Maximum number of keys the browser may report for one storage area.
pub const MAX_STORAGE_KEYS: u32 = 16_384;

/// A Web Storage operation. The browser selects the profile or tab and
/// origin from the pending turn, checks access and owns key order and quotas.
///
/// Get, Set and Remove require one sealed [`Utf16::Storage`] attachment even
/// for empty strings. Set concatenates the key and value without separators.
/// Each byte count and their sum must fit [`MAX_STORAGE_BYTES`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StorageRequest {
    /// Read the key count, also checking access for the storage getter.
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
    /// Absent key, unsuccessful conditional acquisition or request no longer queued.
    Missing,
    /// Successful storage update or accepted lock operation.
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

fn text_pair(first: u32, second: u32) -> Result<Option<usize>, Error> {
    let bytes = first.checked_add(second).ok_or(Error::AttachmentTooLarge)?;
    Utf16::Storage.attachment(first)?;
    Utf16::Storage.attachment(second)?;
    Utf16::Storage.attachment(bytes)
}

impl StorageRequest {
    pub(super) fn attachment_len(self) -> Result<Option<usize>, Error> {
        match self {
            Self::Length | Self::Key { .. } | Self::Clear => Ok(None),
            Self::Get { key_bytes } | Self::Remove { key_bytes } => Utf16::Storage.attachment(key_bytes),
            Self::Set { key_bytes, value_bytes } => text_pair(key_bytes, value_bytes),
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
            Self::LocalStorage { id, serial, .. } | Self::SessionStorage { id, serial, .. }
            | Self::ReadExtensionSetting { id, serial, .. }
            | Self::WriteExtensionSettings { id, serial, .. }
            | Self::WebLock { id, serial, .. }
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
            FromPage::LocalStorage { serial, request, .. }
            | FromPage::SessionStorage { serial, request, .. } => (serial, result.answers(*request)),
            FromPage::ReadExtensionSetting { serial, .. } => (serial, matches!(result, Text { .. } | Missing | Denied | Limit | Internal)),
            FromPage::WriteExtensionSettings { serial, .. } => (serial, matches!(result, Done | Quota | Denied | Limit | Internal)),
            FromPage::WebLock { serial, command, .. } => (serial, command.accepts(*result)),
            FromPage::QueryActiveTab { serial, .. } => (serial, matches!(result, Text { .. } | Denied | Limit | Internal)),
            FromPage::OpenExtensionOptions { serial, .. } => (serial, matches!(result, Done | Denied | Limit | Internal)),
            _ => return Err(Error::UnexpectedReply),
        };
        if *id != pending.id() || serial != expected || !accepted { return Err(Error::UnexpectedReply); }
        Ok(())
    }
}
