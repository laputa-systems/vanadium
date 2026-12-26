use crate::{Error, MAX_BOX_COORDINATE};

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
        let range = -MAX_BOX_COORDINATE..=MAX_BOX_COORDINATE;
        if !range.contains(&x) || !range.contains(&y) { return Err(Error::InvalidMouseInput); }
        Ok(Self { x, y, action })
    }

    /// Horizontal coordinate relative to the viewport's left edge.
    pub fn x(self) -> f64 { self.x }

    /// Vertical coordinate relative to the viewport's top edge.
    pub fn y(self) -> f64 { self.y }

    /// The move or button transition supplied by the browser.
    pub fn action(self) -> MouseAction { self.action }
}
