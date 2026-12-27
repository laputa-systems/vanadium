//! The document's window is created lazily at its first executable script.
//! Its pinned realm follows the parsed tree into the live page.

use super::report::Report;
use super::{CookieError, CookieHooks, Error, NavigatorIdentity, StorageError, StorageHooks, window};
use super::window::{request, storage};
use js_engine::{Buf, Context, EvaluationError, Gc, Goal, JsResult, Lease, Realm, Shared, Stop, Throw, Value, cell};
use web_api_dom::CookieAccess;

cell! { struct Root { realm: Gc<Realm>, requests: Gc<request::Queue> } }

pub(super) struct Press {
    pub target: std::num::NonZeroU32,
    pub count: u8,
}

pub(super) struct Scripts {
    root: Lease<Root>,
    cookies: Option<Shared<CookieAccess>>,
    storage: Option<Shared<storage::Access>>,
    pub pressed: Option<Press>,
}

pub(super) fn failure(cx: &Context, reason: &'static str) -> Error {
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

pub(super) fn checkpoint(cx: &Context) -> JsResult<bool> {
    let mut failed = false;
    cx.poll()?;
    while let Err(error) = cx.run_jobs() {
        error.exception()?;
        failed = true;
        cx.poll()?;
    }
    Ok(failed)
}

impl Scripts {
    pub(super) fn requests(&self) -> Lease<request::Queue> {
        self.root.requests.get().borrow().expect("the page pins its request queue")
    }

    pub(super) fn realm(&self) -> Gc<Realm> { self.root.realm.get() }

    pub(super) fn position(&self) -> window::scroll::Position {
        let realm = self.realm().borrow().expect("the page pins its realm");
        window::scroll::Position::of(realm.global_this.get())
    }

    #[cfg(test)]
    pub(super) fn new(cx: &Context, tree: &web_dom::Tree<'_>) -> Result<Self, Error> {
        Self::with_identity(cx, tree, NavigatorIdentity::default(), None, None, None)
    }

    pub(super) fn set_identity(&self, cx: &Context, identity: NavigatorIdentity<'_>) -> Result<(), Error> {
        cx.in_realm(self.realm(), || window::navigator::update(cx, identity))
            .map_err(|_| failure(cx, "navigator update"))
    }

    pub(super) fn with_identity(cx: &Context, tree: &web_dom::Tree<'_>, identity: NavigatorIdentity<'_>,
        hooks: Option<CookieHooks>, storage: Option<StorageHooks>, address: Option<&str>) -> Result<Self, Error> {
        let initialize = || -> JsResult<Self> {
            cx.poll()?;
            let realm = cx.new_realm()?;
            cx.in_realm(realm, || {
                window::initialize(cx, identity)?;
                let cookies = hooks.map(|hooks| Shared::new(CookieAccess::new(hooks, web_protocol::MAX_COOKIE)));
                web_api_dom::install_with_address(cx, tree, cookies.clone(), address)?;
                let storage = storage::install(cx, storage)?;
                let root = cx.heap().try_alloc(Root::new(realm, request::install(cx)?))?;
                Ok(Self { root: root.borrow().expect("the new page root is live"), cookies, storage, pressed: None })
            })
        };
        initialize().map_err(|_| failure(cx, "page initialization"))
    }

    fn begin_turn(&self) {
        if let Some(access) = &self.cookies { access.get().begin_turn(); }
        if let Some(access) = &self.storage { access.get().begin_turn(); }
    }

    pub(super) fn cookie_error(&self) -> Option<CookieError> {
        self.cookies.as_ref()?.get().error()
    }

    pub(super) fn storage_error(&self) -> Option<StorageError> {
        self.storage.as_ref()?.get().error()
    }

    pub(super) fn host_failed(&self) -> bool {
        self.cookie_error().is_some() || self.storage_error().is_some()
    }

    pub(super) fn with_host_jobs<T>(&self, cx: &Context, run: impl FnOnce() -> T) -> T {
        if self.cookies.is_none() && self.storage.is_none() { return run(); }
        cx.with_job_scope(run, || self.host_failed())
    }

    pub(super) fn turn<T>(&self, cx: &Context, run: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
        self.begin_turn();
        let result = self.with_host_jobs(cx, run);
        if matches!(result, Err(Error::Interrupted)) { return result; }
        match self.storage_error() {
            Some(StorageError::Limit) => return Err(Error::Limit),
            Some(StorageError::Internal) => return Err(Error::StorageHost),
            Some(StorageError::Denied | StorageError::Quota) | None => {}
        }
        match self.cookie_error() {
            Some(CookieError::Limit) => Err(Error::Limit),
            Some(CookieError::Internal) => Err(Error::CookieHost),
            // Denial is an ordinary, catchable DOM exception.
            Some(CookieError::Denied) | None => result,
        }
    }

    pub(super) fn execute(&self, cx: &Context, text: &str, report: Option<&Report>) -> Result<(), Error> {
        // Check the parser's UTF-16 source limit before evaluation so a
        // resource failure cannot be mistaken for an ordinary exception.
        const MAX_UNITS: usize = 4 << 20;
        let mut units = Buf::new();
        // Only trusted sources are wrapped. Passing the function directly
        // avoids any temporary global property or page-controlled lookup.
        let (prefix, suffix) = if report.is_some() {
            ("(function(publish){'use strict';\n", "\n})")
        } else { ("", "") };
        let source = [prefix, text, suffix].into_iter().flat_map(str::encode_utf16);
        for (i, unit) in source.enumerate() {
            if i == MAX_UNITS { return Err(Error::Limit); }
            if i % 4096 == 0 { poll(cx)?; }
            units.push(unit);
        }
        self.run(cx, units.as_slice(), report)
    }

    pub(super) fn execute_units(&self, cx: &Context, source: &[u16]) -> Result<(), Error> {
        self.run(cx, source, None)
    }

    fn run(&self, cx: &Context, source: &[u16], report: Option<&Report>) -> Result<(), Error> {
        poll(cx)?;
        let failed = self.turn(cx, || cx.in_realm(self.realm(), || -> JsResult<bool> {
            let result = js_engine::evaluate(cx, source, Goal::Script).map_err(Throw::from);
            let result = match report {
                Some(report) => result.and_then(|script| {
                    cx.call(script, Value::undefined(), &[report.binding(cx)?])
                }),
                None => result,
            };
            // Ordinary page exceptions end their own script or job. An
            // uncaught error installing trusted callbacks invalidates the run.
            if let Err(error) = result { error.exception()?; }
            let jobs_failed = checkpoint(cx)?;
            Ok(result.is_err() || jobs_failed)
        }).map_err(|_| failure(cx, "script execution")))?;
        if failed && let Some(report) = report {
            report.check()?;
            return Err(Error::Failed("host script execution"));
        }
        Ok(())
    }

    pub(super) fn event(&self, cx: &Context, dispatch: impl FnOnce(&Context) -> JsResult<()>) -> Result<(), Error> {
        self.turn(cx, || cx.in_realm(self.realm(), || {
            cx.poll()?;
            dispatch(cx)?;
            checkpoint(cx)?;
            cx.poll()
        }).map_err(|_| failure(cx, "DOM event delivery")))
    }

    pub(super) fn evaluate(&self, cx: &Context, source: &[u16]) -> Result<Value, EvaluationError> {
        self.begin_turn();
        self.with_host_jobs(cx, || cx.in_realm(self.realm(), || {
            let result = js_engine::evaluate(cx, source, Goal::Script);
            if self.host_failed() { return Ok(result); }
            cx.poll()?;
            cx.run_jobs()?;
            Ok(result)
        })).map_err(EvaluationError::Runtime)?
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
