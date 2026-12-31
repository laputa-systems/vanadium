use crate::{Error, MAX_BOX_COORDINATE};

/// Maximum UTF-8 bytes in one text insertion.
pub const MAX_INSERT_TEXT: usize = 4096;

/// Input to the currently focused element. Ordinary key messages support
/// lowercase ASCII letters, digits, space and Enter (carriage return).
/// Backspace (BS) only has down and up phases.
/// The select-all messages represent only the browser's Ctrl+A shortcut.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum KeyboardInput {
    /// Fire keydown without a subsequent character.
    RawDown(char),
    /// Fire keydown and perform the normal default action.
    Down(char),
    /// Deliver the character that follows a raw keydown.
    Character(char),
    /// Release a key.
    Up(char),
    /// Press Ctrl+A with the selectAll editing command.
    SelectAllDown,
    /// Release Ctrl+A.
    SelectAllUp,
    /// Shifted ASCII letter pressed before separate character input.
    ShiftRawDown(char),
    /// Uppercase ASCII letter typed with Shift.
    ShiftCharacter(char),
    /// Release the shifted ASCII letter.
    ShiftUp(char),
    /// Insert Unicode text as one edit without generating key events.
    Text(String),
    /// Paste plain text supplied by the browser after a seat gesture.
    Paste(String),
}

impl KeyboardInput {
    pub(super) fn validate(&self) -> Result<(), Error> {
        match self {
            Self::Text(text) | Self::Paste(text) if text.len() <= MAX_INSERT_TEXT => Ok(()),
            Self::SelectAllDown | Self::SelectAllUp => Ok(()),
            Self::Down('\x08') | Self::Up('\x08') => Ok(()),
            Self::ShiftRawDown('A'..='Z') | Self::ShiftCharacter('A'..='Z') | Self::ShiftUp('A'..='Z') => Ok(()),
            Self::RawDown(key) | Self::Down(key) | Self::Character(key) | Self::Up(key)
                if matches!(key, 'a'..='z' | '0'..='9' | ' ' | '\r') => Ok(()),
            _ => Err(Error::InvalidKeyboardInput),
        }
    }
}

fn bounded(value: f64) -> bool { (-MAX_BOX_COORDINATE..=MAX_BOX_COORDINATE).contains(&value) }

/// A move or a change to the primary mouse button. Press and release
/// carry the browser's click count, including zero when unspecified.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MouseAction {
    Move,
    Press { click_count: u8 },
    Release { click_count: u8 },
}

/// Viewport-relative mouse input in CSS pixels. The page resolves the target
/// from current layout, including when the pointer lies outside the viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouseInput {
    x: f64,
    y: f64,
    action: MouseAction,
}

// Only the constructor initializes the coordinates and it excludes NaN.
impl Eq for MouseInput {}

impl MouseInput {
    /// Preserve fractional coordinates without clamping them to a viewport.
    ///
    /// ```
    /// use std::num::NonZeroU64;
    /// use web_protocol::{FromPage, MouseAction, MouseInput, ToPage};
    /// let id = NonZeroU64::MIN;
    /// let input = MouseInput::new(1.25, -0.5, MouseAction::Move)?;
    /// let request = ToPage::Mouse { id, width: 800, height: 600, input };
    /// assert_eq!(ToPage::decode(&request.encode()?)?, request);
    /// FromPage::MouseProcessed { id }.validate_reply(&request)?;
    /// # Ok::<(), web_protocol::Error>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`Error::InvalidMouseInput`] for non-finite coordinates or
    /// absolute values greater than [`MAX_BOX_COORDINATE`].
    pub fn new(x: f64, y: f64, action: MouseAction) -> Result<Self, Error> {
        if !bounded(x) || !bounded(y) { return Err(Error::InvalidMouseInput); }
        Ok(Self { x, y, action })
    }

    /// Horizontal coordinate relative to the viewport's left edge.
    pub fn x(self) -> f64 { self.x }

    /// Vertical coordinate relative to the viewport's top edge.
    pub fn y(self) -> f64 { self.y }

    /// The move or button transition supplied by the browser.
    pub fn action(self) -> MouseAction { self.action }
}

/// A wheel action in CSS pixels, independent of mouse button transitions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelInput {
    x: f64,
    y: f64,
    delta_x: f64,
    delta_y: f64,
}

// Construction excludes NaN from every component.
impl Eq for WheelInput {}

impl WheelInput {
    /// Preserve viewport coordinates and signed pixel deltas without rounding.
    ///
    /// ```
    /// use std::num::NonZeroU64;
    /// use web_protocol::{FromPage, ToPage, WheelInput};
    /// let id = NonZeroU64::MIN;
    /// let input = WheelInput::new(5.25, -0.5, -3.75, 20.5)?;
    /// let request = ToPage::Wheel { id, width: 800, height: 600, input };
    /// assert_eq!(ToPage::decode(&request.encode()?)?, request);
    /// FromPage::WheelProcessed { id }.validate_reply(&request)?;
    /// # Ok::<(), web_protocol::Error>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`Error::InvalidWheelInput`] for non-finite coordinates or
    /// deltas, or magnitudes greater than [`MAX_BOX_COORDINATE`].
    pub fn new(x: f64, y: f64, delta_x: f64, delta_y: f64) -> Result<Self, Error> {
        if ![x, y, delta_x, delta_y].into_iter().all(bounded) { return Err(Error::InvalidWheelInput); }
        Ok(Self { x, y, delta_x, delta_y })
    }

    /// Horizontal position relative to the left edge of the viewport.
    pub fn x(self) -> f64 { self.x }

    /// Vertical position relative to the top edge of the viewport.
    pub fn y(self) -> f64 { self.y }

    /// Horizontal scroll delta, positive to the right.
    pub fn delta_x(self) -> f64 { self.delta_x }

    /// Vertical scroll delta, positive downwards.
    pub fn delta_y(self) -> f64 { self.delta_y }
}
