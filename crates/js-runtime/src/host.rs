//! Services supplied by an embedder. Heap references retained by a host
//! belong in traced cells reachable from [`Context::state`].

use crate::{Context, JsResult, Value};

/// The UTC offset in effect over a half-open interval, in epoch nanoseconds.
/// Missing bounds mean that there is no earlier or later transition.
#[derive(Clone, Copy, Debug)]
pub struct ZoneInterval {
    pub name: Value,
    pub offset_ns: i64,
    pub start_ns: Option<i128>,
    pub end_ns: Option<i128>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compilation { Eval, Function }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection { Unhandled, Handled }

/// A module load can complete later. The host retains the capability in its
/// traced state until it can resolve it with the module or reject with an error.
#[derive(Clone, Copy, Debug)]
pub struct ModuleRequest {
    pub referrer: Value,
    pub specifier: Value,
    pub attributes: Value,
    pub resolve: Value,
    pub reject: Value,
}

/// The agent calls all methods on its own thread. Notifications only signal
/// the event loop. It runs [`Context::run_jobs`] at a checkpoint after script
/// execution has returned. Unprovided services cause an uncatchable stop.
pub trait Host {
    /// Nanoseconds since the Unix epoch.
    fn now(&self, cx: &Context) -> JsResult<i128> {
        Err(cx.unsupported("host clock"))
    }

    /// Query the named zone, or the system zone when no name is supplied.
    fn time_zone(&self, cx: &Context, _name: Option<&[u16]>, _instant_ns: i128) -> JsResult<ZoneInterval> {
        Err(cx.unsupported("host time zone"))
    }

    fn random_seed(&self, cx: &Context) -> JsResult<u64> {
        Err(cx.unsupported("host random seed"))
    }

    fn load_module(&self, cx: &Context, _request: ModuleRequest) -> JsResult<()> {
        Err(cx.unsupported("host module loading"))
    }

    fn import_meta(&self, cx: &Context, _module: Value, _meta: Value) -> JsResult<()> {
        Err(cx.unsupported("host import.meta"))
    }

    fn may_compile_strings(&self, cx: &Context, _kind: Compilation, _source: Value) -> JsResult<bool> {
        Err(cx.unsupported("host string compilation policy"))
    }

    fn job_queued(&self, _cx: &Context) {}

    fn rejection_changed(&self, _cx: &Context, _promise: Value, _change: Rejection) {}

    fn cleanup_ready(&self, _cx: &Context, _registry: Value) {}

    fn console(&self, cx: &Context, _text: &[u16]) -> JsResult<()> {
        Err(cx.unsupported("host console"))
    }
}

pub(super) struct Detached;
impl Host for Detached {}

impl Context {
    pub fn host(&self) -> &'static dyn Host { self.host }

    /// Check embedder policy before parsing a dynamic source.
    ///
    /// # Errors
    /// A refusal throws EvalError. A host failure propagates unchanged.
    pub fn check_compilation(&self, kind: Compilation, source: Value) -> JsResult<()> {
        self.poll()?;
        if !self.host.may_compile_strings(self, kind, source)? {
            return Err(self.eval_error("Code generation from strings disallowed for this context"));
        }
        self.poll()
    }
}
