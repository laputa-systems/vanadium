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
        Some(Stop::Terminated) => Error::Interrupted,
        None => Error::Failed(reason),
    }
}

pub(super) fn poll(cx: &Context) -> Result<(), Error> {
    cx.poll().map_err(|_| failure(cx, "page loading"))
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

    pub(super) fn execute(&self, cx: &Context, text: &str) -> Result<(), Error> {
        // Check the parser's UTF-16 source limit before evaluation so a
        // resource failure cannot be mistaken for an ordinary exception.
        const MAX_UNITS: usize = 4 << 20;
        let mut units = Buf::new();
        for (i, unit) in text.encode_utf16().enumerate() {
            if i == MAX_UNITS { return Err(Error::Limit); }
            if i % 4096 == 0 { poll(cx)?; }
            units.push(unit);
        }
        self.execute_units(cx, units.as_slice())
    }

    pub(super) fn execute_units(&self, cx: &Context, source: &[u16]) -> Result<(), Error> {
        poll(cx)?;
        cx.in_realm(self.0.realm.get(), || {
            // An uncaught exception ends that script or job. The host does
            // not yet dispatch error events. Stops still abort the load.
            if let Err(error) = js_engine::evaluate(cx, source, Goal::Script) {
                Throw::from(error).exception()?;
            }
            cx.poll()?;
            while let Err(error) = cx.run_jobs() {
                error.exception()?;
                cx.poll()?;
            }
            Ok(())
        }).map_err(|_| failure(cx, "script execution"))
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

#[test]
fn pending_cancellation_prevents_first_and_subsequent_script_effects() {
    let cx = Context::new(16 << 20, false).unwrap();
    let tree = web_dom::Tree::new(&cx).unwrap();
    let scripts = Scripts::new(&cx, &tree).unwrap();
    let mut source = Buf::new();
    for unit in "var n = (n || 0) + 1".encode_utf16() { source.push(unit); }
    for expected in [1., 2.] {
        cx.termination_flag().request();
        assert_eq!(scripts.execute_units(&cx, source.as_slice()), Err(Error::Interrupted));
        assert_eq!(cx.take_stop(), None);
        scripts.execute_units(&cx, source.as_slice()).unwrap();
        let n = scripts.evaluate(&cx, &[u16::from(b'n')]).unwrap();
        assert_eq!(n.as_number(), Some(expected));
    }
}
