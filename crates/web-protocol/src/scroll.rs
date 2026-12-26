use crate::{Error, frame_bytes};

/// Largest layout edge or absolute scroll target in whole CSS pixels.
pub const MAX_SCROLL_EXTENT: u32 = 16_000_000;

// The desktop layout reserves one classic scrollbar per axis at scale one.
const SCROLLBAR_WIDTH: u32 = 15;

/// The page's current document geometry and scroll position at scale one.
///
/// All fields use whole CSS pixels. A client dimension may be zero when
/// the corresponding scrollbar consumes the viewport. A bar can remain
/// after reflow removes overflow. Validate against the requested viewport
/// with [`crate::FromPage::validate_reply`].
///
/// ```
/// use std::num::NonZeroU64;
/// use web_protocol::{FromPage, ToPage, ViewportMetrics};
/// let id = NonZeroU64::MIN;
/// let request = ToPage::Scroll { id, width: 100, height: 80, x: 0, y: 100 };
/// let metrics = ViewportMetrics {
///     client_width: 85, client_height: 80, content_width: 85, content_height: 120,
///     x: 0, y: 40,
/// };
/// FromPage::Viewport { id, metrics }.validate_reply(&request)?;
/// # Ok::<(), web_protocol::Error>(())
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ViewportMetrics {
    pub client_width: u32,
    pub client_height: u32,
    pub content_width: u32,
    pub content_height: u32,
    pub x: u32,
    pub y: u32,
}

impl ViewportMetrics {
    pub(super) fn validate(self) -> Result<(), Error> {
        // Even an empty client must fit inside a nonempty, bounded viewport.
        frame_bytes(self.client_width.max(1), self.client_height.max(1))?;
        for (client, content, offset) in [
            (self.client_width, self.content_width, self.x),
            (self.client_height, self.content_height, self.y),
        ] {
            if content > MAX_SCROLL_EXTENT || content.checked_sub(client).is_none_or(|end| offset > end) {
                return Err(Error::InvalidViewport);
            }
        }
        Ok(())
    }

    pub(super) fn check_viewport(self, width: u32, height: u32) -> Result<(), Error> {
        let vertical = self.client_width < width;
        let horizontal = self.client_height < height;
        let expected_width = if vertical { width.saturating_sub(SCROLLBAR_WIDTH) } else { width };
        let expected_height = if horizontal { height.saturating_sub(SCROLLBAR_WIDTH) } else { height };
        if self.client_width != expected_width || self.client_height != expected_height
            || (!vertical && self.content_height > self.client_height)
            || (!horizontal && self.content_width > self.client_width)
            || (vertical && width < SCROLLBAR_WIDTH && !horizontal)
            || (horizontal && height < SCROLLBAR_WIDTH && !vertical) {
            return Err(Error::UnexpectedReply);
        }
        Ok(())
    }

    pub(super) fn check_scroll(self, x: u32, y: u32) -> Result<(), Error> {
        let end_x = self.content_width.checked_sub(self.client_width).ok_or(Error::InvalidViewport)?;
        let end_y = self.content_height.checked_sub(self.client_height).ok_or(Error::InvalidViewport)?;
        if self.x != x.min(end_x) || self.y != y.min(end_y) { return Err(Error::UnexpectedReply); }
        Ok(())
    }
}
