use crate::Error;
use std::num::NonZeroU8;

/// Maximum number of isolated worlds in one live document.
pub const MAX_WORLDS: u8 = 32;

/// Browser-selected isolated world slot local to a single document.
///
/// The slot carries no permissions. The browser retains names and public
/// execution context IDs. The default world has no slot.
///
/// ```
/// use web_protocol::{Error, MAX_WORLDS, WorldSlot};
///
/// assert_eq!(WorldSlot::new(0), Err(Error::InvalidWorldSlot));
/// assert_eq!(WorldSlot::new(MAX_WORLDS)?.get(), MAX_WORLDS);
/// # Ok::<(), Error>(())
/// ```
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct WorldSlot(NonZeroU8);

impl WorldSlot {
    /// Check a document-local slot number independently of world creation.
    ///
    /// # Errors
    /// Returns [Error::InvalidWorldSlot] for zero or a number above [MAX_WORLDS].
    pub fn new(number: u8) -> Result<Self, Error> {
        let slot = NonZeroU8::new(number).ok_or(Error::InvalidWorldSlot)?;
        if number > MAX_WORLDS { return Err(Error::InvalidWorldSlot); }
        Ok(Self(slot))
    }

    /// Return the one-based wire number.
    pub fn get(self) -> u8 { self.0.get() }
}
