use super::{Destination, Error, Host, Loader, Viewport, scripts::Scripts, sheets};
use js_engine::{Buf, Context, EvaluationError, Value};

#[derive(Debug)]
pub(super) struct Loaded<'a> {
    pub(super) tree: web_dom::Tree<'a>,
    styles: web_css::Styles,
}

impl<'a> Loaded<'a> {
    pub(super) fn load(cx: &'a Context, path: &str, bytes: &[u8], host: &mut impl Host) -> Result<(Self, Option<Scripts>), Error> {
        let mut scripts = None;
        let mut loader = Loader::new(cx, host, path, bytes.len())?;
        let mut styles = web_css::Styles::default();
        let mut next = 1;
        let tree = web_html::parse_with_script_sources(cx, bytes, |tree, source| -> Result<(), Error> {
            // Finish blocking sheets in source order before entering the window.
            sheets(tree, next, &mut loader, &mut styles)?;
            next = tree.count();
            let external;
            let text = match source {
                web_html::Script::Inline(text) => text,
                web_html::Script::External(reference) => {
                    external = loader.read(reference, Destination::ClassicScript)?;
                    let text = std::str::from_utf8(external.as_ref()).map_err(|_| Error::Unsupported("script encoding"))?;
                    text.strip_prefix('\u{feff}').unwrap_or(text)
                }
            };
            let window = match &scripts {
                Some(window) => window,
                None => scripts.insert(Scripts::new(cx, tree)?),
            };
            window.execute(cx, text)
        })?;
        sheets(&tree, next, &mut loader, &mut styles)?;
        Ok((Self { tree, styles }, scripts))
    }

    pub(super) fn layout(&mut self, view: Viewport) -> Result<web_layout::Layout, Error> {
        Ok(web_layout::layout(&self.tree, &mut self.styles, view.width, view.height)?)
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
        let (loaded, scripts) = Loaded::load(cx, path, bytes, host)?;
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
    /// Returns an error for an invalid tree or exhausted resource budget.
    pub fn serialize(&self) -> Result<String, Error> {
        Ok(web_html::serialize(&self.loaded.tree)?)
    }

    /// Rebuild layout and return straight RGBA over white at this viewport.
    ///
    /// # Errors
    /// Returns unsupported rendering features and layout or paint budget failures.
    pub fn render(&mut self, viewport: Viewport) -> Result<Buf<u8>, Error> {
        self.loaded.render(viewport)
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
