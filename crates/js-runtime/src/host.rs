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

/// Services for an agent created by [`Context::with_host`].
///
/// The agent calls the host on its own thread. Borrow the supplied context
/// and slices only during the call. Keep any values needed by a later call in
/// traced cells reachable from that context's [`Context::state`]. A host can
/// serve multiple contexts. Never mix their heap references. Another thread
/// can request cancellation through [`Context::termination_flag`].
///
/// Notifications default to no action. They may wake the event loop, which
/// calls [`Context::run_jobs`] after script execution has returned.
///
/// ```
/// use js_runtime::{Context, Host, JsResult};
/// struct FixedClock;
/// impl Host for FixedClock {
///     fn now(&self, _: &Context) -> JsResult<i128> { Ok(0) }
/// }
/// let cx = Context::with_host(1 << 20, false, &FixedClock)?;
/// assert_eq!(cx.host().now(&cx)?, 0);
/// # Ok::<(), js_runtime::Throw>(())
/// ```
///
/// # Errors
/// Fallible services default to an uncatchable [`Context::unsupported`] stop.
/// Return a JavaScript exception for a script-visible error. Propagate engine
/// errors with `?` so memory, termination and unsupported stops reach the
/// outermost embedder call. Only that boundary calls [`Context::take_stop`].
pub trait Host {
    /// Nanoseconds since the Unix epoch.
    ///
    /// # Errors
    /// Return an error if the host cannot read the clock.
    fn now(&self, cx: &Context) -> JsResult<i128> {
        Err(cx.unsupported("host clock"))
    }

    /// Query the named zone, or the system zone when no name is supplied.
    ///
    /// # Errors
    /// Return an error if the host cannot determine the interval at this instant.
    fn time_zone(&self, cx: &Context, _name: Option<&[u16]>, _instant_ns: i128) -> JsResult<ZoneInterval> {
        Err(cx.unsupported("host time zone"))
    }

    /// Supply a seed for the agent's pseudorandom generator.
    ///
    /// # Errors
    /// Return an error if the seed source is unavailable.
    fn random_seed(&self, cx: &Context) -> JsResult<u64> {
        Err(cx.unsupported("host random seed"))
    }

    /// Accept an import request. On success, resolve or reject its capability
    /// exactly once, retaining it in traced state if completion is deferred.
    ///
    /// # Errors
    /// Return an error if the request cannot be accepted. Report failures
    /// after acceptance through the request's rejection capability.
    fn load_module(&self, cx: &Context, _request: ModuleRequest) -> JsResult<()> {
        Err(cx.unsupported("host module loading"))
    }

    /// Populate the supplied `import.meta` object for this module.
    ///
    /// # Errors
    /// Propagate failures to obtain metadata or define its properties.
    fn import_meta(&self, cx: &Context, _module: Value, _meta: Value) -> JsResult<()> {
        Err(cx.unsupported("host import.meta"))
    }

    /// Decide whether the agent may compile this source before it parses it.
    ///
    /// # Errors
    /// Deny compilation with `Ok(false)` so [`Context::check_compilation`]
    /// throws EvalError. Return an error if the policy check itself fails.
    fn may_compile_strings(&self, cx: &Context, _kind: Compilation, _source: Value) -> JsResult<bool> {
        Err(cx.unsupported("host string compilation policy"))
    }

    /// Schedule a job checkpoint after the current script returns.
    fn job_queued(&self, _cx: &Context) {}

    /// Notify the event loop of a change in promise rejection handling.
    fn rejection_changed(&self, _cx: &Context, _promise: Value, _change: Rejection) {}

    /// Notify the event loop that a finalization registry has work ready.
    fn cleanup_ready(&self, _cx: &Context, _registry: Value) {}

    /// Write a line of UTF-16 text to the host console.
    ///
    /// # Errors
    /// Return an error if the host cannot write the line.
    fn console(&self, cx: &Context, _text: &[u16]) -> JsResult<()> {
        Err(cx.unsupported("host console"))
    }
}

pub(super) struct Detached;
impl Host for Detached {}

impl Context {
    /// Return the service provider shared by every realm of this agent.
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
