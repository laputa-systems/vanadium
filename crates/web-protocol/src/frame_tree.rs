//! Same-origin children of the top document. A local key only relates
//! observations within one renderer. Browser target and loader IDs, URLs,
//! and the security origin stay on the browser side.

use std::num::{NonZeroU32, NonZeroU64};

use crate::Error;

/// Maximum number of direct local children in one response.
pub const MAX_LOCAL_FRAMES: usize = 16;

/// UTF-8 name budget per child when all slots carry fetch serials.
/// The count, keys, source tags, serials and lengths use the same packet.
pub const MAX_FRAME_NAME: usize =
    (crate::MAX_RESOURCE_PACKET - crate::wire::HEADER - 1) / MAX_LOCAL_FRAMES - (8 + 1 + 4 + 2);

/// Source of a child document. Resolve network documents against the
/// browser's successful child fetches for this commit only.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameDocument {
    /// Initial about:blank.
    Blank,
    /// The parent supplied inline HTML.
    Inline,
    /// Serial from the matching [child fetch](crate::FromPage::Fetch).
    Fetched(NonZeroU32),
}

/// One live direct child, in tree order. Removal retires its key.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalFrame {
    /// Document-local navigable identity. Never a CDP identifier.
    pub key: NonZeroU64,
    /// How the browser can identify the current document.
    pub document: FrameDocument,
    /// Browsing context name.
    pub name: String,
}

pub(super) fn validate(frames: &[LocalFrame]) -> Result<(), Error> {
    if frames.len() > MAX_LOCAL_FRAMES { return Err(Error::InvalidFrame); }
    for (i, frame) in frames.iter().enumerate() {
        if frame.name.len() > MAX_FRAME_NAME || frames[..i].iter().any(|other| {
            other.key == frame.key || matches!(frame.document, FrameDocument::Fetched(_)) && frame.document == other.document
        }) {
            return Err(Error::InvalidFrame);
        }
    }
    Ok(())
}
