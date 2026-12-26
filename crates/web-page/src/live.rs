use super::{Destination, Error, Host, Loader, Source, Viewport, scripts, sheets};
use super::report::Report;
use super::scripts::Scripts;
use super::text::{Font, Masks};
use js_engine::{Buf, Context, EvaluationError, Value};

mod inspection;

#[derive(Debug)]
pub(super) struct Loaded<'a> {
    pub(super) tree: web_dom::Tree<'a>,
    styles: web_css::Styles,
}

impl<'a> Loaded<'a> {
    pub(super) fn load(cx: &'a Context, path: &str, bytes: &[u8], host: &mut impl Host) -> Result<(Self, Option<Scripts>), Error> {
        Self::load_with_scripts(cx, path, bytes, host, &[], None)
    }

    pub(super) fn load_with_scripts(cx: &'a Context, path: &str, bytes: &[u8], host: &mut impl Host,
        initial: &[&[u16]], report: Option<&Report>) -> Result<(Self, Option<Scripts>), Error> {
        if initial.len() > web_protocol::MAX_PRELOADS { return Err(Error::Limit); }
        let mut remaining = web_protocol::MAX_SCRIPT;
        for &source in initial {
            remaining = remaining.checked_sub(std::mem::size_of_val(source)).ok_or(Error::Limit)?;
        }
        let mut scripts = None;
        let mut loader = Loader::new(cx, host, path, bytes.len())?;
        let mut styles = web_css::Styles::default();
        let mut next = 1;
        let tree = web_html::parse_with_events(cx, bytes, |tree, event| -> Result<(), Error> {
            let source = match event {
                web_html::ParseEvent::DocumentStart => {
                    if !initial.is_empty() {
                        let window = scripts.insert(Scripts::new(cx, tree)?);
                        for &source in initial {
                            window.execute_units(cx, source)?;
                        }
                    }
                    return Ok(());
                }
                web_html::ParseEvent::Script(source) => source,
            };
            // Finish blocking sheets in source order before entering the window.
            sheets(tree, next, &mut loader, &mut styles)?;
            next = tree.count();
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
                None => scripts.insert(Scripts::new(cx, tree)?),
            };
            window.execute(cx, text, binding)?;
            if let Some(report) = report { report.deliver(cx, loader.host)?; }
            Ok(())
        })?;
        sheets(&tree, next, &mut loader, &mut styles)?;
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
}

impl std::fmt::Debug for Page<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Page").field("nodes", &self.loaded.tree.count()).finish_non_exhaustive()
    }
}

impl<'a> Page<'a> {
    /// Parse HTML, load author styles once and bind the tree to a fresh window.
    /// Inline and external classic scripts run in parser order with a job checkpoint after each.
    /// Ordinary exceptions end the current script or job. Error events are not dispatched.
    /// The host, decoded document path and input bytes are borrowed only for loading.
    ///
    /// # Errors
    /// Returns the first resource, parsing, style or realm initialization error.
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
        let (loaded, scripts) = Loaded::load_with_scripts(cx, path, bytes, host, scripts, None)?;
        let scripts = match scripts {
            Some(scripts) => scripts,
            None => Scripts::new(cx, &loaded.tree)?,
        };
        Ok(Self { cx, loaded, scripts })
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

    /// Rebuild layout and return straight RGBA over white at this viewport.
    ///
    /// # Errors
    /// Returns unsupported rendering features and layout or paint budget failures.
    pub fn render(&mut self, viewport: Viewport) -> Result<Buf<u8>, Error> {
        self.loaded.render(viewport)
    }

    /// Rebuild CSS pixel geometry with one borrowed host face. Layout uses
    /// the viewport width and height independently of the device scale.
    /// Shaping callbacks must not run page code.
    ///
    /// # Errors
    /// Returns an interruption, a layout limit or the first layout or font error.
    pub fn layout_with_text(&mut self, viewport: Viewport, font: &mut impl Font) -> Result<web_layout::Layout, Error> {
        self.loaded.layout_with_text(self.cx, viewport, font)
    }

    /// Render straight RGBA over white using one host face for shaping and glyph coverage.
    /// The face is borrowed only for this frame. Its callbacks must not run page code.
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
        self.loaded.render_with_text(self.cx, viewport, font)
    }

    /// Evaluate a UTF-16 classic script and run the agent's job checkpoint.
    /// Declarations persist across calls. Retain returned values according to
    /// the usual engine rooting rules if further allocations can occur.
    ///
    /// # Errors
    /// Returns syntax errors, script or job exceptions and uncatchable stops.
    /// Check [`Context::take_stop`] before describing an exception.
    pub fn evaluate(&self, source: &[u16]) -> Result<Value, EvaluationError> {
        self.scripts.evaluate(self.cx, source)
    }
}

#[cfg(test)]
mod tests;
