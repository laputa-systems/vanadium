//! Document-local inspector references. A request that retained an object
//! names it by the original request number. The browser assigns separate
//! opaque, session-scoped names to clients.

use std::num::NonZeroU64;

use crate::{Error, MAX_SCRIPT};

/// Maximum number of live inspector roots per document.
pub const MAX_OBJECTS: usize = 256;

/// Maximum number of arguments to an inspector function, excluding its receiver.
pub const MAX_CALL_ARGUMENTS: usize = 64;

/// Result requested by the browser for an inspector call.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallMode {
    /// Keep an object result rooted until explicit release or page teardown.
    Handle,
    /// Return a copy without awaiting a Promise.
    Value,
    /// Await a Promise with the same polling rules as [crate::ToPage::AwaitValue].
    AwaitValue,
}

/// A call argument. Only JSON arguments consume attachment bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallArgument {
    /// No value was supplied.
    Undefined,
    /// Reuse an earlier result in this document.
    Object(NonZeroU64),
    /// A UTF-16LE JSON value after the declaration and any prior JSON arguments.
    Json { bytes: u32 },
}

/// Inspector classification determined without invoking page code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObjectKind {
    /// Ordinary object or other unclassified object.
    Object,
    /// Callable object.
    Function,
    /// Array.
    Array,
    /// DOM node.
    Node,
    /// Promise.
    Promise,
}

pub(super) fn call_bytes(
    id: NonZeroU64,
    receiver: Option<NonZeroU64>,
    declaration: u32,
    arguments: &[CallArgument],
) -> Result<usize, Error> {
    if receiver.is_some_and(|object| object >= id) || arguments.len() > MAX_CALL_ARGUMENTS {
        return Err(Error::InvalidCall);
    }
    let length = |bytes: u32| {
        if bytes == 0 { return Err(Error::InvalidCall); }
        if bytes % 2 != 0 { return Err(Error::OddUtf16Length); }
        Ok(bytes)
    };
    let mut total = length(declaration)?;
    for argument in arguments {
        match *argument {
            CallArgument::Object(object) if object >= id => return Err(Error::InvalidCall),
            CallArgument::Json { bytes } => {
                total = total.checked_add(length(bytes)?).ok_or(Error::AttachmentTooLarge)?;
            }
            _ => {}
        }
    }
    if total as usize > MAX_SCRIPT { return Err(Error::AttachmentTooLarge); }
    Ok(total as usize)
}
