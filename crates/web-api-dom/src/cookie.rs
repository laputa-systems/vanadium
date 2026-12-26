//! HTML document cookie access. The host alone resolves document authority.

use super::{Document, document_receiver, exception};
use js_engine::{Args, Context, JsResult, Lease, Limit, Throw, Value};
use std::cell::Cell;
use std::fmt;

/// Synchronous cookie operations for the active document.
///
/// ```
/// use web_api_dom::{CookieError, CookieHooks};
/// let denied = CookieHooks {
///     read: || Err(CookieError::Denied),
///     write: |_| Err(CookieError::Denied),
/// };
/// assert_eq!((denied.read)(), Err(CookieError::Denied));
/// ```
#[derive(Clone, Copy, Debug)]
pub struct CookieHooks {
    /// Read the current script-visible string, including the empty string.
    pub read: fn() -> Result<String, CookieError>,
    /// Process one assignment without revealing whether storage changed.
    pub write: fn(&str) -> Result<(), CookieError>,
}

/// Outcome of a failed host cookie exchange.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CookieError {
    /// The active document cannot access cookies. Throw a SecurityError.
    Denied,
    /// The operation exceeded a host or value limit.
    Limit,
    /// The active host is unavailable or the exchange failed.
    Internal,
}

impl CookieError {
    /// Return the diagnostic for a host accepting static messages.
    pub const fn message(self) -> &'static str {
        match self {
            Self::Denied => "document cookie access denied",
            Self::Limit => "document cookie limit exceeded",
            Self::Internal => "document cookie host failure",
        }
    }
}

impl fmt::Display for CookieError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(self.message()) }
}

impl std::error::Error for CookieError {}

/// Document-local callbacks and the last uncatchable cookie failure.
#[derive(Debug)]
pub struct CookieAccess {
    hooks: CookieHooks,
    max_bytes: usize,
    error: Cell<Option<CookieError>>,
}

impl CookieAccess {
    /// Configure a fresh document with a per-value UTF-8 byte limit.
    pub fn new(hooks: CookieHooks, max_bytes: usize) -> Self {
        Self { hooks, max_bytes, error: Cell::new(None) }
    }

    /// Clear the previous failure before entering a new script turn.
    pub fn begin_turn(&self) { self.error.set(None); }

    /// Return the current turn's resource or host failure, excluding ordinary exceptions.
    pub fn error(&self) -> Option<CookieError> { self.error.get() }

    fn failure(&self, cx: &Context, document: &Document, error: CookieError) -> Throw {
        match error {
            CookieError::Denied => match exception::security(cx, document.exception_prototype.get()) {
                Ok(value) => cx.throw(value),
                Err(stop) => stop,
            },
            CookieError::Internal | CookieError::Limit => {
                // The engine's uncatchable resource unwind has no host payload.
                // Preserve the precise cause for the page boundary before unwinding.
                self.error.set(Some(error));
                Limit.into()
            }
        }
    }
}

fn receiver(cx: &Context, args: Args<'_>) -> JsResult<Lease<Document>> {
    document_receiver(cx, args.this())?.borrow().ok_or_else(|| cx.type_error("Illegal invocation"))
}

pub(super) fn read(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let document = receiver(cx, args)?;
    let access = document.cookies.get().ok_or_else(|| cx.unsupported("document.cookie"))?.get();
    cx.poll()?;
    let result = (access.hooks.read)();
    cx.poll()?;
    let text = result.map_err(|error| access.failure(cx, &document, error))?;
    if text.len() > access.max_bytes { return Err(access.failure(cx, &document, CookieError::Limit)); }
    cx.string(&text)
}

pub(super) fn write(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let document = receiver(cx, args)?;
    // Web IDL converts the assignment once, after the brand check. This can
    // reenter either accessor or collect the heap before any host operation.
    let value = cx.to_string(args.get(0))?;
    let access = document.cookies.get().ok_or_else(|| cx.unsupported("document.cookie"))?.get();
    let text = cx.with_str(value, |units| -> JsResult<String> {
        let limit = || access.failure(cx, &document, CookieError::Limit);
        if units.len() > access.max_bytes { return Err(limit()); }
        let mut text = String::with_capacity(units.len());
        for ch in char::decode_utf16(units.iter().copied()) {
            let ch = ch.map_err(|_| cx.unsupported("unpaired surrogate in document.cookie"))?;
            if text.len() + ch.len_utf8() > access.max_bytes { return Err(limit()); }
            text.push(ch);
        }
        Ok(text)
    })??;
    cx.poll()?;
    let result = (access.hooks.write)(&text);
    cx.poll()?;
    result.map_err(|error| access.failure(cx, &document, error))?;
    Ok(Value::undefined())
}
