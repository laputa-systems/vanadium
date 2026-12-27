use crate::{Error, MAX_SCRIPT, MAX_SELECTOR, MAX_STORAGE_BYTES, MAX_STRING};

/// UTF-16LE attachment roles with distinct byte limits.
///
/// Encoding and decoding preserve every code unit, including a leading byte
/// order mark and unpaired surrogates. Neither operation adds a terminator.
///
/// ```
/// use web_protocol::Utf16;
///
/// let units = [0xd800, 0, 0xdc00];
/// let bytes = Utf16::Script.encode(&units)?;
/// assert_eq!(bytes, [0, 0xd8, 0, 0, 0, 0xdc]);
/// assert_eq!(Utf16::Script.decode(&bytes)?, units);
/// # Ok::<(), web_protocol::Error>(())
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Utf16 {
    /// Source of a classic script.
    Script,
    /// Document title or a string returned or thrown by a script.
    String,
    /// Selector source supplied to a node query.
    Selector,
    /// A localStorage key, key and value, or returned string.
    Storage,
}

impl Utf16 {
    fn check(self, len: usize) -> Result<(), Error> {
        let limit = match self {
            Self::Script => MAX_SCRIPT,
            Self::String => MAX_STRING,
            Self::Selector => MAX_SELECTOR,
            Self::Storage => MAX_STORAGE_BYTES,
        };
        if len > limit { return Err(Error::AttachmentTooLarge); }
        if len % 2 != 0 { return Err(Error::OddUtf16Length); }
        Ok(())
    }

    pub(super) fn attachment(self, bytes: u32) -> Result<Option<usize>, Error> {
        let len = usize::try_from(bytes).map_err(|_| Error::AttachmentTooLarge)?;
        self.check(len)?;
        Ok(Some(len))
    }

    /// Encode code units into a bounded attachment.
    ///
    /// # Errors
    /// Rejects oversized input before allocating the output.
    pub fn encode(self, units: &[u16]) -> Result<Vec<u8>, Error> {
        let len = units.len().checked_mul(2).ok_or(Error::AttachmentTooLarge)?;
        self.check(len)?;
        let mut bytes = Vec::with_capacity(len);
        for unit in units { bytes.extend_from_slice(&unit.to_le_bytes()); }
        Ok(bytes)
    }

    /// Decode a complete attachment after the transport checks its declared size.
    ///
    /// # Errors
    /// Rejects oversized input or a partial code unit before allocating the output.
    pub fn decode(self, bytes: &[u8]) -> Result<Vec<u16>, Error> {
        self.check(bytes.len())?;
        let (pairs, _) = bytes.as_chunks::<2>();
        Ok(pairs.iter().copied().map(u16::from_le_bytes).collect())
    }
}
