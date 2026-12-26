use super::{Error, Host, Viewport, sheets, window};
use js_engine::{Buf, Context, EvaluationError, Gc, Goal, JsResult, Lease, Realm, Stop, Value, cell};

#[derive(Debug)]
pub(super) struct Loaded<'a> {
    pub(super) tree: web_dom::Tree<'a>,
    styles: web_css::Styles,
}

impl<'a> Loaded<'a> {
    pub(super) fn load(cx: &'a Context, path: &str, bytes: &[u8], host: &mut impl Host) -> Result<Self, Error> {
        let tree = web_html::parse(cx, bytes)?;
        let styles = sheets(&tree, path, host)?;
        Ok(Self { tree, styles })
    }

    pub(super) fn layout(&mut self, view: Viewport) -> Result<web_layout::Layout, Error> {
        Ok(web_layout::layout(&self.tree, &mut self.styles, view.width, view.height)?)
    }

    pub(super) fn render(&mut self, view: Viewport) -> Result<Buf<u8>, Error> {
        Ok(web_paint::paint(&self.layout(view)?, view.width, view.height, view.scale)?)
    }
}

cell! { struct Root { realm: Gc<Realm> } }

/// A single parsed document with its own persistent JavaScript realm.
/// Keep the page on the context's thread. A page pins its realm even when
/// the embedder stores it outside the collector's scanned stack.
///
/// ```
/// # fn load(cx: &js_engine::Context, host: &mut impl web_page::Host) -> Result<(), web_page::Error> {
/// let mut page = web_page::Page::load(cx, "/", b"<body id=main>", host)?;
/// let viewport = web_page::Viewport { width: 80, height: 60, scale: 1 };
/// assert!(page.serialize()?.contains("main"));
/// assert_eq!(page.render(viewport)?.as_slice().len(), 80 * 60 * 4);
/// # Ok(())
/// # }
/// ```
pub struct Page<'a> {
    cx: &'a Context,
    loaded: Loaded<'a>,
    root: Lease<Root>,
}

impl std::fmt::Debug for Page<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Page").field("nodes", &self.loaded.tree.count()).finish_non_exhaustive()
    }
}

impl<'a> Page<'a> {
    /// Parse HTML, load author styles once and bind the tree to a fresh window.
    /// The host, decoded document path and input bytes are borrowed only for loading.
    ///
    /// # Errors
    /// Returns the first resource, parsing, style or realm initialization error.
    pub fn load(cx: &'a Context, path: &str, bytes: &[u8], host: &mut impl Host) -> Result<Self, Error> {
        let loaded = Loaded::load(cx, path, bytes, host)?;
        let initialize = || -> JsResult<_> {
            let realm = cx.new_realm()?;
            cx.in_realm(realm, || {
                window::initialize(cx)?;
                web_api_dom::install(cx, &loaded.tree)?;
                Ok(cx.heap().try_alloc(Root::new(realm))?.borrow().expect("the new page root is live"))
            })
        };
        let root = initialize().map_err(|_| match cx.take_stop() {
            Some(Stop::Memory) => Error::Limit,
            Some(Stop::Unsupported(feature)) => Error::Unsupported(feature),
            Some(Stop::Terminated) => Error::Failed("page initialization interrupted"),
            None => Error::Failed("page initialization"),
        })?;
        Ok(Self { cx, loaded, root })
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
        self.cx.in_realm(self.root.realm.get(), || {
            let result = js_engine::evaluate(self.cx, source, Goal::Script);
            self.cx.poll()?;
            self.cx.run_jobs()?;
            Ok(result)
        }).map_err(EvaluationError::Runtime)?
    }
}

#[cfg(test)]
mod tests;
