//! Partial port of V8 src/execution/messages.cc: native exceptions without formatting stack frames.
//! Partial port of V8 src/execution/stack-guard.cc: stack and termination checks.

use crate::{Attributes, Context, Descriptor, Intrinsic, JsError, Limit, TerminationFlag, Value};

pub type JsResult<T> = Result<T, Throw>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop { Unsupported(&'static str), Memory, Terminated }

#[derive(Clone, Copy, Debug)]
#[must_use]
pub struct Throw(Result<Value, Stop>);

impl std::fmt::Display for Throw {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_ok() { "JavaScript exception" } else { "Execution stopped" })
    }
}

impl std::error::Error for Throw {}

impl Throw {
    pub fn exception(self) -> JsResult<Value> { self.0.map_err(|_| self) }
}

impl From<Limit> for Throw {
    fn from(_: Limit) -> Self { Self(Err(Stop::Memory)) }
}

impl Context {
    pub fn throw(&self, value: Value) -> Throw { Throw(Ok(value)) }

    fn stop(&self, reason: Stop) -> Throw {
        let reason = self.pending.get().unwrap_or(reason);
        self.pending.set(Some(reason));
        Throw(Err(reason))
    }

    pub fn unsupported(&self, name: &'static str) -> Throw { self.stop(Stop::Unsupported(name)) }
    pub fn termination_flag(&self) -> TerminationFlag { self.termination.clone() }

    pub fn poll(&self) -> JsResult<()> {
        if let Some(stop) = self.pending.get() { return Err(self.stop(stop)); }
        if self.heap.limit_pending() { return Err(self.stop(Stop::Memory)); }
        if self.termination.requested() { return Err(self.stop(Stop::Terminated)); }
        Ok(())
    }

    /// Acknowledge a stop at the outermost embedder boundary.
    pub fn take_stop(&self) -> Option<Stop> {
        if self.depth.get() != 0 { return None; }
        let pending = self.pending.take();
        let memory = self.heap.take_limit();
        let terminated = self.termination.requested();
        if terminated { self.termination.clear(); }
        pending.or(memory.then_some(Stop::Memory)).or(terminated.then_some(Stop::Terminated))
    }

    pub fn check_stack(&self) -> JsResult<()> {
        self.poll()?;
        if !self.heap.has_stack_space(64 * 1024) {
            return Err(self.range_error("Maximum call stack size exceeded"));
        }
        Ok(())
    }

    pub fn error_object(&self, prototype: Intrinsic, name: &str, message: &str) -> JsResult<Value> {
        let mut proto = self.intrinsic(prototype);
        if proto.same_bits(Value::undefined()) { proto = self.intrinsic(Intrinsic::ObjectPrototype); }
        let name = self.string(name)?;
        let message = self.string(message)?;
        let value = self.heap.try_alloc(JsError::new(self.object_base(proto, None)?, name, message, Value::undefined()))?;
        let error = Value::from(value);
        if self.intrinsic(prototype).same_bits(Value::undefined()) {
            self.define_property(error, self.key("name")?, Descriptor::data(name, Attributes::METHOD))?;
        }
        self.define_property(error, self.key("message")?, Descriptor::data(message, Attributes::METHOD))?;
        Ok(error)
    }

    fn error(&self, prototype: Intrinsic, name: &str, message: &str) -> Throw {
        match self.error_object(prototype, name, message) {
            Ok(value) => self.throw(value),
            Err(error) => error,
        }
    }

    pub fn type_error(&self, message: &str) -> Throw { self.error(Intrinsic::TypeErrorPrototype, "TypeError", message) }
    pub fn range_error(&self, message: &str) -> Throw { self.error(Intrinsic::RangeErrorPrototype, "RangeError", message) }
    pub fn reference_error(&self, message: &str) -> Throw { self.error(Intrinsic::ReferenceErrorPrototype, "ReferenceError", message) }
    pub fn syntax_error(&self, message: &str) -> Throw { self.error(Intrinsic::SyntaxErrorPrototype, "SyntaxError", message) }
    pub fn eval_error(&self, message: &str) -> Throw { self.error(Intrinsic::EvalErrorPrototype, "EvalError", message) }
    pub fn uri_error(&self, message: &str) -> Throw { self.error(Intrinsic::URIErrorPrototype, "URIError", message) }
    pub fn incompatible(&self, name: &str, receiver: Value) -> Throw {
        self.type_error(&format!("Method {name} called on incompatible receiver {}", self.type_of(receiver)))
    }
}
