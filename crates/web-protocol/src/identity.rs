//! Effective browser-supplied navigator values.

use crate::wire::{Reader, append_text};
use crate::Error;
use std::fmt;

const MAX_USER_AGENT: usize = 4096;
const MAX_PLATFORM: usize = 256;
const MAX_LANGUAGE: usize = 128;
const MAX_LANGUAGES: usize = 32;
const _: () = assert!(MAX_LANGUAGES <= u8::MAX as usize);
pub(super) const MAX_PAYLOAD: usize =
    2 + MAX_USER_AGENT + 2 + MAX_PLATFORM + 1 + MAX_LANGUAGES * (2 + MAX_LANGUAGE);

/// Reason a browser-supplied navigator identity cannot be used.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IdentityError {
    /// A string or the language list exceeds its bound.
    Limit,
    /// A value is empty or contains a control character.
    InvalidValue,
    /// There is no primary language.
    MissingLanguage,
}

impl IdentityError {
    /// Return the diagnostic for a host that accepts only static messages.
    pub const fn message(self) -> &'static str {
        match self {
            Self::Limit => "navigator identity exceeds the size limit",
            Self::InvalidValue => "invalid navigator value",
            Self::MissingLanguage => "missing navigator language",
        }
    }
}

impl fmt::Display for IdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(self.message()) }
}

impl std::error::Error for IdentityError {}

/// Effective navigator values in preference order, independent of HTTP headers.
///
/// ```
/// use web_protocol::Identity;
/// let identity = Identity::new("Browser".into(), "Linux".into(), vec!["fr".into(), "en".into()])?;
/// assert_eq!(identity.languages()[0], "fr");
/// # Ok::<(), web_protocol::IdentityError>(())
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Identity {
    user_agent: String,
    platform: String,
    languages: Vec<String>,
}

impl Identity {
    /// Construct a validated navigator identity for a page.
    ///
    /// # Errors
    /// Returns the first failure described by [`Self::validate`].
    pub fn new(user_agent: String, platform: String, languages: Vec<String>) -> Result<Self, IdentityError> {
        Self::validate(&user_agent, &platform, &languages)?;
        Ok(Self { user_agent, platform, languages })
    }

    /// Check borrowed navigator fields without copying them.
    ///
    /// # Errors
    /// Returns [`IdentityError::InvalidValue`] for empty strings or controls,
    /// [`IdentityError::MissingLanguage`] for an empty list and [`IdentityError::Limit`]
    /// above 32 languages or the UTF-8 byte limits of 4096 for the user agent,
    /// 256 for the platform and 128 per language.
    pub fn validate(user_agent: &str, platform: &str, languages: &[impl AsRef<str>]) -> Result<(), IdentityError> {
        fn field(value: &str, limit: usize) -> Result<(), IdentityError> {
            if value.len() > limit { return Err(IdentityError::Limit); }
            if value.is_empty() || value.contains(char::is_control) {
                return Err(IdentityError::InvalidValue);
            }
            Ok(())
        }
        field(user_agent, MAX_USER_AGENT)?;
        field(platform, MAX_PLATFORM)?;
        if languages.is_empty() { return Err(IdentityError::MissingLanguage); }
        if languages.len() > MAX_LANGUAGES { return Err(IdentityError::Limit); }
        for language in languages { field(language.as_ref(), MAX_LANGUAGE)?; }
        Ok(())
    }

    /// Value of `navigator.userAgent`.
    pub fn user_agent(&self) -> &str { &self.user_agent }

    /// Value of `navigator.platform`.
    pub fn platform(&self) -> &str { &self.platform }

    /// Preferred languages, with `navigator.language` first.
    pub fn languages(&self) -> &[String] { &self.languages }

    pub(super) fn payload_len(&self) -> usize {
        2 + self.user_agent.len() + 2 + self.platform.len() + 1
            + self.languages.iter().map(|value| 2 + value.len()).sum::<usize>()
    }

    pub(super) fn write(&self, out: &mut Vec<u8>) -> Result<(), Error> {
        append_text(out, &self.user_agent)?;
        append_text(out, &self.platform)?;
        // Construction bounds this immutable list by MAX_LANGUAGES, which fits in one byte.
        out.push(self.languages.len() as u8);
        for language in &self.languages { append_text(out, language)?; }
        Ok(())
    }

    pub(super) fn read(reader: &mut Reader<'_>) -> Result<Self, Error> {
        fn field(reader: &mut Reader<'_>, limit: usize) -> Result<String, Error> {
            let len = usize::from(u16::from_le_bytes(reader.read()?));
            if len > limit { return Err(Error::InvalidIdentity(IdentityError::Limit)); }
            reader.utf8(len)
        }
        let user_agent = field(reader, MAX_USER_AGENT)?;
        let platform = field(reader, MAX_PLATFORM)?;
        let count = usize::from(reader.byte()?);
        if count > MAX_LANGUAGES { return Err(Error::InvalidIdentity(IdentityError::Limit)); }
        let mut languages = Vec::with_capacity(count);
        for _ in 0..count { languages.push(field(reader, MAX_LANGUAGE)?); }
        Self::new(user_agent, platform, languages).map_err(Error::InvalidIdentity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validated_language_count_occupies_one_byte() {
        for count in 1..=32 {
            let identity = Identity::new("A".into(), "B".into(), vec!["fr".into(); count]).unwrap();
            let mut payload = Vec::new();
            identity.write(&mut payload).unwrap();
            assert_eq!(usize::from(payload[6]), count, "language count {count}");
            let mut reader = Reader(&payload);
            assert_eq!(Identity::read(&mut reader), Ok(identity), "language count {count}");
            reader.finish().unwrap();
        }
        for count in [33, 255, 256] {
            let languages = vec!["fr".into(); count];
            assert_eq!(Identity::new("A".into(), "B".into(), languages), Err(IdentityError::Limit), "{count}");
        }
    }
}
