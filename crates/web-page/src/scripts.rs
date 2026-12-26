//! The document's window is created lazily at its first executable script.
//! Its pinned realm follows the parsed tree into the live page.

use super::{Error, window};
use js_engine::{Buf, Context, EvaluationError, Gc, Goal, JsResult, Lease, Realm, Stop, Throw, Value, cell};

cell! { struct Root { realm: Gc<Realm> } }

pub(super) struct Scripts(Lease<Root>);

fn failure(cx: &Context, reason: &'static str) -> Error {
    match cx.take_stop() {
        Some(Stop::Memory) => Error::Limit,
        Some(Stop::Unsupported(feature)) => Error::Unsupported(feature),
        Some(Stop::Terminated) => Error::Failed("page execution interrupted"),
        None => Error::Failed(reason),
    }
}

impl Scripts {
    pub(super) fn new(cx: &Context, tree: &web_dom::Tree<'_>) -> Result<Self, Error> {
        let initialize = || -> JsResult<Self> {
            cx.poll()?;
            let realm = cx.new_realm()?;
            cx.in_realm(realm, || {
                window::initialize(cx)?;
                web_api_dom::install(cx, tree)?;
                let root = cx.heap().try_alloc(Root::new(realm))?;
                Ok(Self(root.borrow().expect("the new page root is live")))
            })
        };
        initialize().map_err(|_| failure(cx, "page initialization"))
    }

    pub(super) fn inline(&self, cx: &Context, text: &str) -> Result<(), Error> {
        let mut units = Buf::new();
        for unit in text.encode_utf16() { units.push(unit); }
        cx.in_realm(self.0.realm.get(), || {
            // An uncaught exception ends that script or job. The host does
            // not yet dispatch error events. Stops still abort the load.
            if let Err(error) = js_engine::evaluate(cx, units.as_slice(), Goal::Script) {
                Throw::from(error).exception()?;
            }
            cx.poll()?;
            while let Err(error) = cx.run_jobs() {
                error.exception()?;
                cx.poll()?;
            }
            Ok(())
        }).map_err(|_| failure(cx, "inline script execution"))
    }

    pub(super) fn evaluate(&self, cx: &Context, source: &[u16]) -> Result<Value, EvaluationError> {
        cx.in_realm(self.0.realm.get(), || {
            let result = js_engine::evaluate(cx, source, Goal::Script);
            cx.poll()?;
            cx.run_jobs()?;
            Ok(result)
        }).map_err(EvaluationError::Runtime)?
    }
}
