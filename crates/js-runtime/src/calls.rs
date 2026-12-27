//! Partial port of V8 src/execution/arguments.h: JavaScript argument access.
//! Partial port of V8 src/execution/execution.cc: native and interpreted function dispatch.
//! Partial port of V8 src/execution/microtask-queue.cc: explicit job checkpoints.

use crate::{Context, Function, FunctionDetails, Gc, Intrinsic, JsResult, List, Registers, Shared, Slots, Value};

pub type Builtin = fn(&Context, Args<'_>) -> JsResult<Value>;

#[derive(Clone, Copy, Debug)]
pub struct Hooks {
    pub call: Builtin,
    pub construct: Builtin,
    pub compile_function: Builtin,
    pub eval: Builtin,
    pub resume: Builtin,
    pub capture_stack: Builtin,
    pub import: Builtin,
    pub evaluate_module: Builtin,
}

impl Default for Hooks {
    fn default() -> Self {
        Self {
            call: |cx, _| Err(cx.unsupported("script call")),
            construct: |cx, _| Err(cx.unsupported("script construct")),
            compile_function: |cx, _| Err(cx.unsupported("Function")),
            eval: |cx, _| Err(cx.unsupported("eval")),
            resume: |cx, _| Err(cx.unsupported("generator resume")),
            capture_stack: |cx, _| Err(cx.unsupported("stack capture")),
            import: |cx, _| Err(cx.unsupported("import")),
            evaluate_module: |cx, _| Err(cx.unsupported("module evaluation")),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Args<'frame> {
    registers: &'frame Registers,
    start: usize,
    count: usize,
    captures: Slots,
}

impl Args<'_> {
    pub fn count(self) -> usize { self.count }
    pub fn this(self) -> Value { self.registers.get(self.start) }
    pub fn callee(self) -> Value { self.registers.get(self.start + 1) }
    pub fn new_target(self) -> Value { self.registers.get(self.start + 2) }
    pub fn get(self, index: usize) -> Value {
        if index < self.count { self.registers.get(self.start + 3 + index) }
        else { Value::undefined() }
    }
    pub fn captured(self, index: usize) -> Value { self.captures.get(index).unwrap_or(Value::undefined()) }
}

impl Context {
    fn function(&self, native: Option<Builtin>, captures: &[Value], source: Value, start: u32, end: u32) -> JsResult<Value> {
        let slots = self.list();
        for &value in captures {
            self.poll()?;
            slots.push(self.heap(), value)?;
        }
        let proto = self.intrinsic_or_object(Intrinsic::FunctionPrototype);
        let data = if native.is_none() { slots.get(0).unwrap_or(Value::undefined()) } else { Value::undefined() };
        let details = self.heap.try_alloc(FunctionDetails::new(slots, source, start, end, false, None))?;
        let f = Function::new(self.object_base(proto, None)?, self.realm(), native.map(Shared::new),
            data, native.is_none(), self.list(), details);
        Ok(self.heap.try_alloc(f)?.into())
    }

    pub fn native_function(&self, builtin: Builtin, captures: &[Value]) -> JsResult<Value> {
        self.function(Some(builtin), captures, Value::undefined(), 0, 0)
    }

    pub fn script_function(&self, source: Value, start: u32, end: u32, data: Value) -> JsResult<Value> {
        self.function(None, &[data], source, start, end)
    }

    pub fn is_callable(&self, value: Value) -> bool { value.downcast::<Function>().is_some() }
    pub fn is_constructor(&self, value: Value) -> bool {
        value.downcast::<Function>().and_then(Gc::borrow).is_some_and(|f| f.constructible.get())
    }

    pub fn call(&self, callee: Value, receiver: Value, args: &[Value]) -> JsResult<Value> {
        self.invoke(callee, receiver, args.len(), |i| args.get(i).copied(), Value::undefined())
    }

    pub fn call_list(&self, callee: Value, receiver: Value, args: List) -> JsResult<Value> {
        self.invoke(callee, receiver, args.len(), |i| args.get(i), Value::undefined())
    }

    pub fn construct(&self, callee: Value, args: &[Value], new_target: Value) -> JsResult<Value> {
        if !self.is_constructor(new_target) { return Err(self.type_error("not a constructor")); }
        self.invoke(callee, Value::undefined(), args.len(), |i| args.get(i).copied(), new_target)
    }

    pub fn construct_list(&self, callee: Value, args: List, new_target: Value) -> JsResult<Value> {
        if !self.is_constructor(new_target) { return Err(self.type_error("not a constructor")); }
        self.invoke(callee, Value::undefined(), args.len(), |i| args.get(i), new_target)
    }

    fn invoke(&self, callee: Value, receiver: Value, count: usize,
              get: impl Fn(usize) -> Option<Value>, target: Value) -> JsResult<Value> {
        self.check_stack()?;
        let constructing = !target.same_bits(Value::undefined());
        let f = callee.downcast::<Function>().and_then(Gc::borrow)
            .ok_or_else(|| self.type_error(if constructing { "not a constructor" } else { "not a function" }))?;
        if constructing && !f.constructible.get() { return Err(self.type_error("not a constructor")); }
        let registers = self.heap.registers();
        let start = registers.push_frame(count.saturating_add(3))
            .ok_or_else(|| self.range_error("Maximum call stack size exceeded"))?;
        registers.set(start, receiver);
        registers.set(start + 1, callee);
        registers.set(start + 2, target);
        let depth = self.depth.get();
        self.depth.set(depth + 1);
        let result = self.in_realm(f.realm.get(), || {
            for i in 0..count {
                self.poll()?;
                registers.set(start + 3 + i, get(i).expect("argument count comes from the unchanged source list"));
            }
            let entry = if let Some(native) = f.native.get() { *native.get() }
                else if constructing { self.hooks.get().construct } else { self.hooks.get().call };
            let captures = f.details.get().borrow().expect("the function lease traces its details").captures.get();
            entry(self, Args { registers, start, count, captures })
        });
        registers.truncate(start);
        self.depth.set(depth);
        result
    }

    pub fn enqueue_job(&self, job: Builtin, captures: &[Value]) -> JsResult<()> {
        self.heap.jobs().push(&self.heap, self.native_function(job, captures)?)?;
        self.host().job_queued(self);
        self.poll()
    }

    /// Run an embedder turn and discard its unstarted jobs if `aborted`
    /// reports a fatal host failure after the turn unwinds. Jobs pending on
    /// entry keep their order unless already started by a checkpoint.
    /// Neither script exceptions nor runtime stops imply a host failure.
    ///
    /// Inside a script call or job checkpoint only `run` executes. The outer
    /// embedder turn remains responsible for reporting any host failure.
    /// The scope does not run a checkpoint or acknowledge pending stops.
    /// Use a read-only host status check for `aborted`. Jobs it enqueues
    /// also belong to this scope. Keep managed results rooted across it.
    pub fn with_job_scope<T>(&self, run: impl FnOnce() -> T, aborted: impl FnOnce() -> bool) -> T {
        if self.draining.get() || self.depth.get() != 0 { return run(); }
        let jobs = self.heap.jobs();
        // A complete checkpoint reuses indices from zero. Each enqueue
        // wraps even an identical callback in a fresh native function.
        // Pin the old tail so its address cannot be reused during the turn.
        let tail = jobs.len().checked_sub(1).and_then(|index| {
            let job = jobs.get(index)?;
            Some((index, job, job.downcast::<Function>()?.borrow()?))
        });
        let result = run();
        if aborted() {
            if let Some((index, job, _pin)) = tail
                && jobs.get(index).is_some_and(|current| current.same_bits(job))
            {
                // FIFO leaves the unstarted part of the old prefix intact.
                jobs.truncate(index + 1);
            } else {
                jobs.truncate(0);
                self.job_head.set(0);
            }
        }
        result
    }

    pub fn run_jobs(&self) -> JsResult<()> {
        if self.draining.get() || self.depth.get() != 0 { return Ok(()); }
        self.draining.set(true);
        let result = self.drain_jobs();
        self.draining.set(false);
        result
    }

    fn drain_jobs(&self) -> JsResult<()> {
        let jobs = self.heap.jobs();
        while let Some(job) = jobs.get(self.job_head.get()) {
            self.poll()?;
            let index = self.job_head.get();
            self.job_head.set(index + 1);
            let result = self.call(job, Value::undefined(), &[]);
            jobs.set(index, Value::undefined());
            self.heap.end_job();
            result?;
        }
        jobs.truncate(0);
        self.job_head.set(0);
        self.poll()
    }
}
