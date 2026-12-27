//! Use [`Page`] for repeated evaluations and frames, or [`run`] for a single answer.
//!
//! Pass decoded paths and raw document bytes to [`run`]. Keep resource resolution
//! and output policies in [`Host`]. A failure invalidates the entire answer.
//!
//! ```
//! # fn demo(host: &mut impl web_page::Host) -> Result<(), web_page::Error> {
//! use web_page::{Document, Request, Viewport};
//! let document = Document {
//!     path: "/demo.html",
//!     bytes: b"<!doctype html><div style='height:2px;background:blue'></div>",
//!     request: Request::Pixels,
//!     viewport: Viewport { width: 800, height: 600, scale: 1 },
//! };
//! web_page::run(document, host)?;
//! # Ok(())
//! # }
//! ```

mod live;
mod report;
mod scripts;
mod window;
#[doc(inline)]
pub use live::Page;
#[doc(inline)]
pub use web_api_dom::{CookieError, CookieHooks};
#[doc(inline)]
pub use web_protocol::Destination;
#[doc(inline)]
pub use window::navigator::NavigatorIdentity;
#[doc(inline)]
pub use window::request::{NetworkError, TextRequest, TextResponse};
#[doc(inline)]
pub use window::storage::{StorageError, StorageHooks};

/// Host interfaces for [`Page::layout_with_text`], [`Page::render_with_text`] and [`run_in_with_text`].
pub mod text {
    #[doc(inline)]
    pub use web_dom::{Error, Result};
    #[doc(inline)]
    pub use web_layout::{Font, Glyph, Metrics};
    #[doc(inline)]
    pub use web_paint::{Mask, Masks};
}

use std::fmt;

/// Script heap budget for a fresh one-shot page, in bytes.
pub const DEFAULT_HEAP_BYTES: usize = 32 << 20;
/// Requests per page including the document.
pub const MAX_REQUESTS: usize = 4096;
/// Largest individual resource accepted from a host.
pub const MAX_RESOURCE_BYTES: usize = 16 << 20;
/// Total bytes in the document and resources, counting repeated loads.
pub const MAX_PAGE_BYTES: usize = 64 << 20;

/// Dimensions in CSS pixels and device pixels per CSS pixel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
    pub scale: u32,
}

/// Select a rendering answer or run scripts until completion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Request {
    Dom,
    Layout,
    Pixels,
    /// Complete with [`Answer::Completed`] after all host messages.
    Run,
}

/// The input remains borrowed for the duration of one evaluation.
#[derive(Clone, Copy, Debug)]
pub struct Document<'a> {
    /// Decoded origin-relative path with a leading slash.
    pub path: &'a str,
    pub bytes: &'a [u8],
    pub viewport: Viewport,
    pub request: Request,
}

/// A resolved resource and its content, owned by the caller of [`Host::load`].
#[derive(Debug)]
pub struct Resource<T> {
    /// Use this decoded path as the base of nested requests.
    pub path: String,
    pub source: Source<T>,
}

/// A form navigation to a `text/plain; charset=UTF-8` document.
#[derive(Debug, PartialEq, Eq)]
pub struct FormResponse {
    /// Resolved, decoded origin-relative path of the navigation.
    pub path: String,
    /// Display verbatim as text, even when it contains markup.
    pub text: String,
}

/// Only the host can supply an injected script with a private binding.
#[derive(Debug)]
pub enum Source<T> {
    Bytes(T),
    /// Run with a private lexical `publish(label, number, text)` binding.
    /// Only [`Request::Run`] accepts this source for a classic script.
    /// It runs as a strict function body. Keep the binding private and
    /// never forward it to page code.
    HostScript(&'static str),
}

#[doc(inline)]
pub use web_layout::LayoutBox;

/// One complete result matching the original [`Request`].
#[derive(Clone, Copy, Debug)]
pub enum Answer<'a> {
    /// Serialized HTML in UTF-8.
    Dom(&'a str),
    /// Viewport-relative CSS coordinates, in tree order.
    Layout(&'a [LayoutBox]),
    /// Straight RGBA over white at the requested dimensions, in row-major order.
    Pixels(&'a [u8]),
    /// All host messages have been delivered.
    Completed,
}

/// Page and host failures are distinct from missing engine features.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The host interrupted loading or execution. Discard the partial document.
    Interrupted,
    /// The browser could not complete a document cookie exchange.
    CookieHost,
    /// The browser could not complete a localStorage exchange.
    StorageHost,
    Limit,
    Unavailable(String),
    Failed(&'static str),
    Unsupported(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted => f.write_str("page execution interrupted"),
            Self::CookieHost => CookieError::Internal.fmt(f),
            Self::StorageHost => StorageError::Internal.fmt(f),
            Self::Limit => f.write_str("page resource limit"),
            Self::Unavailable(path) => write!(f, "unavailable resource {path:?}"),
            Self::Failed(reason) => f.write_str(reason),
            Self::Unsupported(name) => write!(f, "unsupported {name}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::CookieHost => Some(&CookieError::Internal),
            Self::StorageHost => Some(&StorageError::Internal),
            _ => None,
        }
    }
}

/// The embedder owns all resource bytes and result sinks.
pub trait Host {
    type Bytes: AsRef<[u8]>;

    /// Supply the committed URL after redirects, including query and fragment.
    ///
    /// The page snapshots this serialized text before any initialization script.
    /// It conveys no authority for requests or cookies. A supplied address must
    /// be nonempty, free of control characters and at most [`web_protocol::MAX_ADDRESS`]
    /// UTF-8 bytes. Without an address, location reads are explicitly unsupported.
    fn document_address(&self) -> Option<&str> { None }

    /// Supply synchronous localStorage operations before initialization scripts run.
    ///
    /// The browser selects the storage area from the active document on every
    /// exchange, bounds operations per turn and enforces atomic writes. Without
    /// hooks, localStorage access is explicitly unsupported.
    fn storage_hooks(&self) -> Option<StorageHooks> { None }

    /// Supply synchronous document cookie hooks for this window.
    ///
    /// The window copies the functions before any initialization scripts run.
    /// The host must scope access to the active document, bound the number of
    /// exchanges in a turn and limit each UTF-8 value to [`web_protocol::MAX_COOKIE`]
    /// bytes. Return [`CookieError::Internal`] if that scope is no longer active.
    /// The default leaves cookie access explicitly unsupported.
    fn cookie_hooks(&self) -> Option<CookieHooks> { None }

    /// Resolve a reference against the decoded path of its requesting resource.
    /// The requesting element specifies the destination independently of the URL.
    /// The host enforces its scheme and resource policy for that destination.
    /// Ordinary pages require bytes for both style sheets and external classic
    /// scripts. Only the test reporter can consume a [`Source::HostScript`].
    ///
    /// # Errors
    /// Returns an error for unavailable or denied resources. Report cancellation
    /// with [`Error::Interrupted`].
    fn load(&mut self, base: &str, reference: &str, destination: Destination) -> Result<Resource<Self::Bytes>, Error>;

    /// Resolve the form action against the decoded document path and POST
    /// the exact bytes serialized by the page, regardless of form encoding.
    ///
    /// # Errors
    /// Returns an error for unsupported submissions, unavailable destinations,
    /// invalid requests, resource limits and interrupted navigation.
    fn submit_form(&mut self, base: &str, action: &str, body: &[u8]) -> Result<FormResponse, Error>;

    /// Forward a host script message, preserving lone UTF-16 surrogates.
    /// The script binding rejects wrong types and numbers outside the exact u32 range.
    /// Messages are delivered after each script and its jobs, in call order.
    /// One run allows 131,072 messages and 4,194,304 UTF-16 units of labels
    /// and text combined. Each label must be valid Unicode of at most 4096 units.
    /// # Errors
    /// Returns an error if the host rejects the message.
    fn publish(&mut self, label: &str, number: u32, text: &[u16]) -> Result<(), Error>;

    /// Deliver the requested answer once, after evaluation is complete.
    /// # Errors
    /// The host can reject malformed, incomplete or oversized answers.
    fn present(&mut self, answer: Answer<'_>) -> Result<(), Error>;
}

impl From<web_dom::Error> for Error {
    fn from(error: web_dom::Error) -> Self {
        match error {
            web_dom::Error::Limit => Self::Limit,
            web_dom::Error::Unsupported(feature) => Self::Unsupported(feature),
        }
    }
}

fn stylesheet_relation(rel: &str) -> Result<bool, Error> {
    let mut stylesheet = false;
    let mut alternate = false;
    for token in rel.split_ascii_whitespace() {
        stylesheet |= token.eq_ignore_ascii_case("stylesheet");
        alternate |= token.eq_ignore_ascii_case("alternate");
        if ["preload", "modulepreload", "prefetch", "preconnect", "dns-prefetch", "prerender", "manifest"]
            .iter().any(|name| token.eq_ignore_ascii_case(name)) {
            return Err(Error::Unsupported("link resource hint"));
        }
    }
    if stylesheet && alternate { return Err(Error::Unsupported("alternate style sheet")); }
    Ok(stylesheet)
}

// The host must bound its reads before returning. Enforce the same limits for
// all embedders at consumption and keep injected sources out of normal pages.
struct Loader<'a, H> {
    cx: &'a js_engine::Context,
    host: &'a mut H,
    path: &'a str,
    requests_left: usize,
    bytes_left: usize,
}

impl<'a, H: Host> Loader<'a, H> {
    fn new(cx: &'a js_engine::Context, host: &'a mut H, path: &'a str, size: usize) -> Result<Self, Error> {
        scripts::poll(cx)?;
        let bytes_left = MAX_PAGE_BYTES.checked_sub(size).ok_or(Error::Limit)?;
        Ok(Self { cx, host, path, requests_left: MAX_REQUESTS - 1, bytes_left })
    }

    fn read(&mut self, reference: &str, destination: Destination) -> Result<Source<H::Bytes>, Error> {
        scripts::poll(self.cx)?;
        self.requests_left = self.requests_left.checked_sub(1).ok_or(Error::Limit)?;
        let resource = self.host.load(self.path, reference, destination);
        // A cancelled host read can also report an ordinary resource failure.
        scripts::poll(self.cx)?;
        let source = resource?.source;
        let size = match &source {
            Source::Bytes(bytes) => bytes.as_ref().len(),
            Source::HostScript(script) => script.len(),
        };
        if size > MAX_RESOURCE_BYTES { return Err(Error::Limit); }
        self.bytes_left = self.bytes_left.checked_sub(size).ok_or(Error::Limit)?;
        Ok(source)
    }
}

#[derive(Default)]
struct Sheets {
    styles: web_css::Styles,
    seen: usize,
}

impl Sheets {
    fn before_script(&mut self, tree: &web_dom::Tree<'_>, loader: &mut Loader<'_, impl Host>) -> Result<(), Error> {
        scripts::poll(loader.cx)?;
        // The open parser can insert before an observed table, shifting
        // preorder positions. Creation keys stay dense and start at one.
        for ordinal in self.seen..tree.count() {
            if ordinal % 256 == 0 { scripts::poll(loader.cx)?; }
            let key = std::num::NonZeroU32::new((ordinal + 1) as u32).ok_or(Error::Limit)?;
            let i = tree.parser_position(key)?;
            let node = tree.node(i)?;
            self.read(tree, i, &node, loader)?;
        }
        self.seen = tree.count();
        scripts::poll(loader.cx)
    }

    fn finish(mut self, tree: &web_dom::Tree<'_>, loader: &mut Loader<'_, impl Host>) -> Result<web_css::Styles, Error> {
        // The parser index is closed. Scan preorder once and buffer only
        // the remaining positions if fresh nodes arrive out of source order.
        let mut positions = js_engine::Buf::new();
        for i in 0..tree.count() {
            if self.seen == tree.count() { break; }
            if i % 256 == 0 { scripts::poll(loader.cx)?; }
            let node = tree.node(i)?;
            let key = node.key().get() as usize;
            if key <= self.seen { continue; }
            if positions.as_slice().is_empty() {
                if key == self.seen + 1 {
                    self.read(tree, i, &node, loader)?;
                    self.seen += 1;
                    continue;
                }
                for _ in self.seen..tree.count() { positions.push(std::cell::Cell::new(None)); }
            }
            positions.as_slice().get(key - self.seen - 1).ok_or(Error::Limit)?.set(Some(i));
        }
        for (offset, position) in positions.as_slice().iter().enumerate() {
            if offset % 256 == 0 { scripts::poll(loader.cx)?; }
            let i = position.get().ok_or(Error::Limit)?;
            let node = tree.node(i)?;
            self.read(tree, i, &node, loader)?;
        }
        scripts::poll(loader.cx)?;
        Ok(self.styles)
    }

    fn read(&mut self, tree: &web_dom::Tree<'_>, i: usize, node: &web_dom::Node,
        loader: &mut Loader<'_, impl Host>) -> Result<(), Error> {
        use web_dom::Data;
        let data = node.data();
        let Data::Element(element) = &*data else { return Ok(()) };
        if !matches!(element.tag.as_str(), "style" | "link") { return Ok(()); }
        if element.tag == "link" && !stylesheet_relation(element.attr("rel").unwrap_or(""))? {
            return Ok(());
        }
        if element.attr("type").is_some_and(|s| !s.is_empty() && !s.eq_ignore_ascii_case("text/css"))
            || element.attr("media").is_some_and(|s| !["", "all", "screen"].iter().any(|v| s.trim_ascii().eq_ignore_ascii_case(v)))
            || ["disabled", "integrity", "crossorigin", "title", "charset"].iter().any(|k| element.attr(k).is_some()) {
            return Err(Error::Unsupported("style sheet options"));
        }
        if element.tag == "link" {
            let href = element.attr("href").filter(|s| !s.trim_ascii().is_empty()).ok_or(Error::Unsupported("style sheet URL"))?;
            let Source::Bytes(bytes) = loader.read(href.trim_ascii(), Destination::Style)? else {
                return Err(Error::Unsupported("injected host script"));
            };
            self.styles.add(bytes.as_ref())?;
        } else if node.end() > i + 1 && let Data::Text(text) = &*tree.node(i + 1)?.data() {
            self.styles.add(text.as_bytes())?;
        }
        Ok(())
    }
}

/// Evaluate one document on a fresh agent thread. Use [`run_in`] for multiple
/// evaluations on one thread.
///
/// # Errors
/// Returns host errors, resource limits and unsupported features without a partial answer.
///
/// # Panics
/// The engine permits only one context per thread. This entry point creates one.
pub fn run(document: Document<'_>, host: &mut impl Host) -> Result<(), Error> {
    let cx = js_engine::Context::new(DEFAULT_HEAP_BYTES, false).map_err(|_| Error::Limit)?;
    run_in(&cx, document, host)
}

/// Evaluate a document with parser-blocking classic scripts in an existing agent's heap.
///
/// # Errors
/// Returns [`Error::Interrupted`] on host cancellation or the first load, rendering
/// or output error. Pending asynchronous requests require a live [`Page`]
/// and return [`Error::Unsupported`] here. For [`Request::Run`] the host must validate completeness
/// when receiving [`Answer::Completed`].
pub fn run_in(cx: &js_engine::Context, document: Document<'_>, host: &mut impl Host) -> Result<(), Error> {
    if document.request == Request::Run {
        let report = report::Report::new(cx)?;
        live::Loaded::one_shot(cx, document.path, document.bytes, host, Some(&report))?;
        scripts::poll(cx)?;
        return host.present(Answer::Completed);
    }
    let mut loaded = live::Loaded::one_shot(cx, document.path, document.bytes, host, None)?;
    let mut present = |answer| {
        scripts::poll(cx)?;
        host.present(answer)
    };
    if document.request == Request::Dom {
        return present(Answer::Dom(&web_html::serialize(&loaded.tree)?));
    }
    if document.request == Request::Layout {
        return present(Answer::Layout(loaded.layout(document.viewport)?.boxes()));
    }
    let pixels = loaded.render(document.viewport)?;
    present(Answer::Pixels(pixels.as_slice()))
}

/// Evaluate one document with a borrowed default face for layout and painting.
/// Fonts are unused for other requests. Neither shaping nor rasterization may
/// run page code. Use a fresh font frame for each request.
///
/// # Errors
/// Returns the errors of [`run_in`] and any font or glyph coverage failure.
/// An interruption during shaping or painting discards the entire answer.
pub fn run_in_with_text(cx: &js_engine::Context, document: Document<'_>, host: &mut impl Host,
    font: &mut (impl text::Font + text::Masks)) -> Result<(), Error> {
    if matches!(document.request, Request::Dom | Request::Run) {
        return run_in(cx, document, host);
    }
    let mut loaded = live::Loaded::one_shot(cx, document.path, document.bytes, host, None)?;
    if document.request == Request::Layout {
        let layout = loaded.layout_with_text(cx, document.viewport, font)?;
        scripts::poll(cx)?;
        return host.present(Answer::Layout(layout.boxes()));
    }
    let frame = loaded.render_with_text(cx, document.viewport, font)?;
    scripts::poll(cx)?;
    host.present(Answer::Pixels(frame.as_slice()))
}

#[cfg(test)]
mod tests;
