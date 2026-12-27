use super::{Destination, Error, Host, Loader, NavigatorIdentity, NetworkError, Source, TextRequest, TextResponse,
    Sheets, Viewport, scripts};
use super::report::Report;
use super::scripts::Scripts;
use super::text::{Font, Masks};
use std::num::NonZeroU64;
use js_engine::{Buf, Context, EvaluationError, Value};

mod input;
mod inspection;
mod scroll;

#[derive(Debug)]
pub(super) struct Loaded<'a> {
    pub(super) tree: web_dom::Tree<'a>,
    styles: web_css::Styles,
}

// A failed checked insertion can report a parser limit while leaving the
// underlying interruption pending. Acknowledge it before returning either tree or error.
pub(super) fn parsed<'a>(cx: &Context, result: Result<web_dom::Tree<'a>, Error>) -> Result<web_dom::Tree<'a>, Error> {
    scripts::poll(cx)?;
    result
}

enum Delivery<'a> { OneShot(Option<&'a Report>), Live(NavigatorIdentity<'a>) }

impl<'a> Loaded<'a> {
    pub(super) fn one_shot(cx: &'a Context, path: &str, bytes: &[u8], host: &mut impl Host,
        report: Option<&Report>) -> Result<Self, Error> {
        let (loaded, scripts) = Self::load_with_scripts(cx, path, bytes, host, &[], Delivery::OneShot(report))?;
        scripts::poll(cx)?;
        if scripts.is_some_and(|window| window.requests().pending()) {
            return Err(Error::Unsupported("asynchronous page requests"));
        }
        Ok(loaded)
    }

    fn load_with_scripts(cx: &'a Context, path: &str, bytes: &[u8], host: &mut impl Host,
        initial: &[&[u16]], delivery: Delivery<'_>) -> Result<(Self, Option<Scripts>), Error> {
        let (report, identity) = match delivery {
            Delivery::OneShot(report) => (report, NavigatorIdentity::default()),
            Delivery::Live(identity) => (None, identity),
        };
        if initial.len() > web_protocol::MAX_PRELOADS { return Err(Error::Limit); }
        let mut remaining = web_protocol::MAX_SCRIPT;
        for &source in initial {
            remaining = remaining.checked_sub(std::mem::size_of_val(source)).ok_or(Error::Limit)?;
        }
        let mut scripts = None;
        scripts::poll(cx)?;
        let address = match host.document_address() {
            Some(url) if url.len() > web_protocol::MAX_ADDRESS => return Err(Error::Limit),
            Some(url) if url.is_empty() || url.chars().any(char::is_control) => {
                return Err(Error::Failed("invalid document address"));
            }
            address => address.map(str::to_owned),
        };
        let hooks = host.cookie_hooks();
        let storage = host.storage_hooks();
        let initialize = |tree: &web_dom::Tree<'_>| {
            Scripts::with_identity(cx, tree, identity, hooks, storage, address.as_deref())
        };
        let mut loader = Loader::new(cx, host, path, bytes.len())?;
        let mut sheets = Sheets::default();
        let tree = web_html::parse_with_events(cx, bytes, |tree, event| -> Result<(), Error> {
            let source = match event {
                web_html::ParseEvent::DocumentStart => {
                    if !initial.is_empty() {
                        let window = scripts.insert(initialize(tree)?);
                        for &source in initial {
                            window.execute_units(cx, source)?;
                        }
                    }
                    return Ok(());
                }
                web_html::ParseEvent::Script(source) => source,
            };
            // Finish blocking sheets in source order before entering the window.
            sheets.before_script(tree, &mut loader)?;
            let external;
            let (text, binding) = match source {
                web_html::Script::Inline(text) => (text, None),
                web_html::Script::External(reference) => {
                    external = loader.read(reference, Destination::ClassicScript)?;
                    match &external {
                        Source::Bytes(bytes) => {
                            let text = std::str::from_utf8(bytes.as_ref()).map_err(|_| Error::Unsupported("script encoding"))?;
                            (text.strip_prefix('\u{feff}').unwrap_or(text), None)
                        }
                        Source::HostScript(script) => {
                            (*script, Some(report.ok_or(Error::Unsupported("injected host script"))?))
                        }
                    }
                }
            };
            let window = match &scripts {
                Some(window) => window,
                None => scripts.insert(initialize(tree)?),
            };
            window.execute(cx, text, binding)?;
            if let Some(report) = report { report.deliver(cx, loader.host)?; }
            Ok(())
        });
        let tree = parsed(cx, tree)?;
        let styles = sheets.finish(&tree, &mut loader)?;
        if scripts.is_none() && matches!(delivery, Delivery::Live(_)) {
            scripts = Some(initialize(&tree)?);
        }
        if let Some(window) = &scripts {
            window.requests().charge_load(loader.requests_left, loader.bytes_left)?;
            window.event(cx, web_api_dom::complete)?;
            if let Some(report) = report { report.deliver(cx, loader.host)?; }
        }
        Ok((Self { tree, styles }, scripts))
    }

    pub(super) fn layout(&mut self, view: Viewport) -> Result<web_layout::Layout, Error> {
        Ok(web_layout::layout(&self.tree, &mut self.styles, view.width, view.height)?)
    }

    pub(super) fn layout_with_text(&mut self, cx: &Context, view: Viewport, font: &mut impl Font)
        -> Result<web_layout::Layout, Error> {
        scripts::poll(cx)?;
        let layout = web_layout::layout_with_font(&self.tree, &mut self.styles, view.width, view.height, font);
        scripts::poll(cx)?;
        Ok(layout?)
    }

    pub(super) fn render_with_text(&mut self, cx: &Context, view: Viewport, font: &mut (impl Font + Masks))
        -> Result<Buf<u8>, Error> {
        let layout = self.layout_with_text(cx, view, font)?;
        let frame = web_paint::paint_with_masks(&layout, view.width, view.height, view.scale, font);
        scripts::poll(cx)?;
        Ok(frame?)
    }

    pub(super) fn render(&mut self, view: Viewport) -> Result<Buf<u8>, Error> {
        Ok(web_paint::paint(&self.layout(view)?, view.width, view.height, view.scale)?)
    }
}

/// A single parsed document with its own persistent JavaScript realm.
/// Keep the page on the context's thread. A page pins its realm even when
/// the embedder stores it outside the collector's scanned stack.
///
/// ```
/// # fn load(cx: &js_engine::Context, host: &mut impl web_page::Host) -> Result<(), web_page::Error> {
/// let mut page = web_page::Page::load(cx, "/", b"<body id=main>", host)?;
/// let viewport = web_page::Viewport { width: 80, height: 60, scale: 1 };
/// assert_eq!(page.title()?, "");
/// assert!(page.serialize()?.contains("main"));
/// assert_eq!(page.render(viewport)?.as_slice().len(), 80 * 60 * 4);
/// # Ok(())
/// # }
/// ```
pub struct Page<'a> {
    cx: &'a Context,
    loaded: Loaded<'a>,
    scripts: Scripts,
    scroll: scroll::Scroll,
}

impl std::fmt::Debug for Page<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Page").field("nodes", &self.loaded.tree.count()).finish_non_exhaustive()
    }
}

impl<'a> Page<'a> {
    /// Parse HTML, load author styles once and bind the tree to a fresh window.
    /// Inline and external classic scripts run in parser order with a job checkpoint after each.
    /// After blocking resources finish, the document becomes interactive,
    /// dispatches DOMContentLoaded, becomes complete and fires Window load.
    /// Listener jobs run before the next callback.
    /// Ordinary exceptions end the current script or job. Error events are not dispatched.
    /// The host, decoded document path and input bytes are borrowed only for loading.
    ///
    /// # Errors
    /// Returns [`Error::Failed`] for an empty address or control characters,
    /// [`Error::Limit`] for an oversized address, or the first resource, parsing,
    /// style or realm initialization error.
    pub fn load(cx: &'a Context, path: &str, bytes: &[u8], host: &mut impl Host) -> Result<Self, Error> {
        Self::load_with_scripts(cx, path, bytes, host, &[])
    }

    /// Run initialization scripts on the empty document before parsing HTML.
    /// Each source is a separate UTF-16 classic script in the same window as
    /// subsequent page scripts and [evaluations](Self::evaluate). Jobs run after
    /// each script. Ordinary exceptions end only that script or job, as in
    /// [`Self::load`]. Sources are borrowed only for loading and never inserted
    /// into the tree.
    ///
    /// ```
    /// # fn load(cx: &js_engine::Context, host: &mut impl web_page::Host) -> Result<(), web_page::Error> {
    /// let mut script = js_engine::Buf::new();
    /// for unit in "let first = document.title".encode_utf16() { script.push(unit); }
    /// let html = b"<title>New</title><body><script>document.body.id = first + document.title</script>";
    /// let page = web_page::Page::load_with_scripts(cx, "/", html, host, &[script.as_slice()])?;
    /// assert!(page.serialize()?.contains("<body id=\"New\">"));
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// Returns [`Error::Limit`] before execution for more than 128 scripts or
    /// more than 1 MiB of combined UTF-16LE source. Other errors are as in
    /// [`Self::load`], including execution stops.
    pub fn load_with_scripts(cx: &'a Context, path: &str, bytes: &[u8], host: &mut impl Host,
        scripts: &[&[u16]]) -> Result<Self, Error> {
        Self::load_with_identity(cx, path, bytes, host, scripts, NavigatorIdentity::default())
    }

    /// Set the window's navigator identity before any initialization script.
    ///
    /// Identity strings are copied into the page realm. Scripts and resources
    /// follow the same order as [`Self::load_with_scripts`].
    ///
    /// # Errors
    /// Returns the same errors as [`Self::load_with_scripts`].
    pub fn load_with_identity(cx: &'a Context, path: &str, bytes: &[u8], host: &mut impl Host,
        scripts: &[&[u16]], identity: NavigatorIdentity<'_>) -> Result<Self, Error> {
        let (loaded, scripts) = Loaded::load_with_scripts(cx, path, bytes, host, scripts, Delivery::Live(identity))?;
        let scripts = scripts.expect("a live document always initializes its window");
        Ok(Self { cx, loaded, scripts, scroll: scroll::Scroll::default() })
    }

    /// Update the existing navigator without executing page code.
    ///
    /// Existing references see the new values. The frozen languages array is
    /// reused until its contents change. Earlier arrays remain unchanged.
    /// This holds even for explicit preferences, where Hydrogen's DevTools
    /// override can instead yield a fresh array on each access.
    /// Pass [`NavigatorIdentity::default()`] to restore the standalone defaults.
    ///
    /// # Errors
    /// Cancellation or allocation failure leaves the previous identity intact.
    pub fn set_identity(&mut self, identity: NavigatorIdentity<'_>) -> Result<(), Error> {
        self.scripts.set_identity(self.cx, identity)
    }

    /// Take the oldest queued text GET for this document.
    /// Resolve the reference against the document URL and enforce browser
    /// policy before fetching. Up to 64 requests can await extraction or
    /// completion. Each send counts against [`crate::MAX_REQUESTS`].
    ///
    /// ```
    /// # fn deny(page: &web_page::Page<'_>) -> Result<(), web_page::Error> {
    /// if let Some(request) = page.take_request()? {
    ///     page.complete_request(request.serial, Err(web_page::NetworkError))?;
    /// }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// Returns an error on cancellation or if the queue cannot be read.
    pub fn take_request(&self) -> Result<Option<TextRequest>, Error> {
        self.scripts.requests().take(self.cx)
    }

    /// Check one [taken request](Self::take_request) without running script or consuming it.
    ///
    /// After an abort or reopen, cancel the transfer and call
    /// [`Self::complete_request`] once with [`NetworkError`] to release the slot.
    /// A live result applies only until the next opportunity to run page code.
    ///
    /// # Errors
    /// Rejects untaken, completed and unknown serials, including serials from
    /// another page. Propagates execution stops, including cancellation.
    pub fn request_state(&self, serial: NonZeroU64) -> Result<web_protocol::RequestState, Error> {
        self.scripts.requests().state(self.cx, serial)
    }

    /// Complete one [taken request](Self::take_request) in the document realm.
    /// Ordinary callback exceptions do not stop subsequent events or jobs.
    /// After an abort or re-open, deliver one reply as usual to release the
    /// slot. Its body counts against the page budget and no callback fires.
    ///
    /// # Errors
    /// Rejects unknown, duplicate and untaken serials, invalid statuses and
    /// responses beyond resource or page limits. Interruptions and execution
    /// stops propagate, and may occur after the reply has been consumed.
    pub fn complete_request(&self, serial: NonZeroU64, result: Result<TextResponse<'_>, NetworkError>)
        -> Result<(), Error> {
        self.scroll.invalidate();
        self.scripts.turn(self.cx, || {
            self.scripts.requests().complete(self.cx, self.scripts.realm(), serial, result)
        })
    }

    /// Read the normalized title directly from the live tree without running script.
    /// Returns an empty string when the document has no title.
    ///
    /// # Errors
    /// Returns a tree or text budget error if the title cannot be read.
    pub fn title(&self) -> Result<String, Error> {
        Ok(self.loaded.tree.title()?)
    }

    /// Serialize the current document as UTF-8 HTML.
    ///
    /// # Errors
    /// Returns an error for cancellation, an invalid tree or exhausted resources.
    pub fn serialize(&self) -> Result<String, Error> {
        self.outer_html(0)
    }

    /// Return straight RGBA over white at this viewport.
    ///
    /// # Errors
    /// Returns unsupported rendering features and layout or paint budget failures.
    pub fn render(&mut self, viewport: Viewport) -> Result<Buf<u8>, Error> {
        if viewport.scale != 1 {
            let pixels = self.loaded.render(viewport)?;
            self.scroll.reset();
            return Ok(pixels);
        }
        let cx = self.cx;
        self.frame(viewport, None)?.paint(cx, None)
    }

    /// Rebuild CSS pixel geometry with one borrowed host face. Layout uses
    /// the viewport width and height independently of the device scale.
    /// This standalone layout requires the document to fit without scrolling.
    /// Use [Self::boxes] for a live viewport with scrollbars.
    /// Shaping callbacks must not run page code.
    ///
    /// # Errors
    /// Returns an interruption, a layout limit or the first layout or font error.
    pub fn layout_with_text(&mut self, viewport: Viewport, font: &mut impl Font) -> Result<web_layout::Layout, Error> {
        self.loaded.layout_with_text(self.cx, viewport, font)
    }

    /// Render straight RGBA over white using one host face for shaping and glyph coverage.
    /// The host provides the same face for every frame as in [Self::viewport].
    /// Only the layout is retained. Font callbacks must not run page code.
    ///
    /// ```
    /// # use web_page::text::{Font, Masks};
    /// # fn draw(page: &mut web_page::Page<'_>, font: &mut (impl Font + Masks)) -> Result<(), web_page::Error> {
    /// let view = web_page::Viewport { width: 800, height: 600, scale: 1 };
    /// let frame = page.render_with_text(view, font)?;
    /// assert_eq!(frame.as_slice().len(), 800 * 600 * 4);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// Returns an interruption or the first layout, font or paint error. Visible text requires scale one.
    pub fn render_with_text(&mut self, viewport: Viewport, font: &mut (impl Font + Masks)) -> Result<Buf<u8>, Error> {
        let cx = self.cx;
        if viewport.scale != 1 {
            let pixels = self.loaded.render_with_text(cx, viewport, font)?;
            self.scroll.reset();
            return Ok(pixels);
        }
        self.frame(viewport, Some(font))?.paint(cx, Some(font))
    }

    /// Identify a host cookie failure after a failed [`Self::evaluate`] call.
    ///
    /// Returns a limit or internal failure until the next script turn starts.
    /// Denied access is an ordinary SecurityError exception and returns `None`.
    pub fn cookie_error(&self) -> Option<crate::CookieError> { self.scripts.cookie_error() }

    /// Identify an uncatchable storage failure in the current script turn.
    ///
    /// Inspect this after a failed evaluation or a subsequent getter invoked
    /// while copying its result. The next script turn clears the failure.
    /// SecurityError and QuotaExceededError are ordinary exceptions and
    /// return `None` here.
    pub fn storage_error(&self) -> Option<crate::StorageError> { self.scripts.storage_error() }

    /// Evaluate a UTF-16 classic script and run the agent's job checkpoint.
    /// Declarations persist across calls. Retain returned values according to
    /// the usual engine rooting rules if further allocations can occur.
    ///
    /// # Errors
    /// Returns syntax errors, script or job exceptions and uncatchable stops.
    /// A fatal cookie or storage failure discards this turn's unstarted jobs.
    /// Check [`Self::cookie_error`], [`Self::storage_error`] and [`Context::take_stop`] before describing an exception.
    pub fn evaluate(&self, source: &[u16]) -> Result<Value, EvaluationError> {
        self.scroll.invalidate();
        self.scripts.evaluate(self.cx, source)
    }
}

#[cfg(test)]
mod tests;
