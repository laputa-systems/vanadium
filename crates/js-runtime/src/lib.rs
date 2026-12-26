//! Partial port of V8 src/execution/isolate.cc: single-agent execution, without debugging or compilation.
//! Partial port of V8 src/objects/contexts.cc: realm globals and intrinsics.
//!
//! ```
//! use js_runtime::{Args, Context, JsResult, Value};
//! fn twice(cx: &Context, args: Args<'_>) -> JsResult<Value> {
//!     cx.add(args.get(0), args.get(0))
//! }
//! let cx = Context::new(1 << 20, true)?;
//! let f = cx.native_function(twice, &[])?;
//! cx.define(cx.global(), cx.key("twice")?, f)?;
//! let result = cx.call(f, Value::undefined(), &[Value::number(3.)])?;
//! assert_eq!(result.as_number(), Some(6.));
//! # Ok::<(), js_runtime::Throw>(())
//! ```

mod builtins;
mod calls;
mod host;
mod errors;
mod strings;
mod objects;
mod operations;
mod types;

use std::cell::Cell;
#[doc(inline)]
pub use js_heap::{
    Buf, Bytes, Derived, Field, Flat, Gc, Heap, Key, Lease, Limit, List, Plain, Registers,
    Shared, Slots, TerminationFlag, Trace, Tracer, Value, Weak, WeakTable, cell,
};
#[doc(inline)]
pub use builtins::{
    Attributes, Constructor, Entry, EntryKey, EntryValue, accessor, alias, constant,
    constructor, getter, method, unsupported_method,
};
#[doc(inline)]
pub use calls::{Args, Builtin, Hooks};
#[doc(inline)]
pub use host::{Compilation, Host, ModuleRequest, Rejection, ZoneInterval};
#[doc(inline)]
pub use errors::{JsResult, Stop, Throw};
#[doc(inline)]
pub use strings::{JsString, MAX_STRING_LENGTH};
#[doc(inline)]
pub use objects::{Descriptor, ObjectKind};
use types::{Shape, Element};
#[doc(inline)]
pub use types::{
    Array, ArrayBuffer, BigInt, BoundFunction, DataView, Date, ElementType, Function,
    FunctionDetails, Generator, Intrinsic, JsError, JsSymbol, Map, ModuleNamespace,
    Object, PrimitiveWrapper, Promise, Proxy, RegExp, Set, Symbol, TypedArray,
};
#[doc(inline)]
pub use operations::{Hint, IteratorRecord};

cell! { pub struct Realm {
    pub global: Value, pub global_this: Value,
    intrinsics: Slots, pub state: Value
} }

cell! { struct Roots {
    realm: Gc<Realm>, embedder: Value, names: List<Option<List<Weak<JsString>>>>,
    symbols: Slots, shapes: List<Weak<Shape>>
} }

pub struct Context {
    heap: Heap,
    roots: Lease<Roots>,
    hooks: Cell<Hooks>,
    host: &'static dyn Host,
    termination: TerminationFlag,
    pending: Cell<Option<Stop>>,
    depth: Cell<usize>,
    job_head: Cell<usize>,
    draining: Cell<bool>,
}

impl std::fmt::Debug for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("depth", &self.depth.get())
            .field("pending", &self.pending.get())
            .finish_non_exhaustive()
    }
}

impl Context {
    /// Create one agent on a thread with known stack bounds.
    /// Use an explicitly sized stack for deep calls. The call guard keeps 64 KiB
    /// for raising an exception and unwinding through the host.
    ///
    /// # Errors
    /// Returns a stop when the initial realm exceeds the heap limit.
    ///
    /// # Panics
    /// Panics if this thread already created a heap or its stack bounds are unavailable.
    pub fn new(limit: usize, stress: bool) -> JsResult<Self> {
        Self::with_host(limit, stress, &host::Detached)
    }

    /// Create an agent with embedder services and a private traced state root.
    ///
    /// # Errors
    /// Returns a stop when the initial realm exceeds the heap limit.
    ///
    /// # Panics
    /// As for [`Context::new`], a thread needs a known stack and no existing heap.
    pub fn with_host(limit: usize, stress: bool, host: &'static dyn Host) -> JsResult<Self> {
        let heap = Heap::new(limit, stress);
        let realm = heap.try_alloc(Realm::new(Value::undefined(), Value::undefined(), heap.list(), Value::undefined()))?;
        let roots = heap.try_alloc(Roots::new(realm, Value::undefined(), heap.list_of(), heap.list(), heap.list_of()))?;
        let cx = Self {
            roots: roots.borrow().expect("freshly allocated context roots are live"), heap,
            hooks: Cell::default(), host, termination: TerminationFlag::new(),
            pending: Cell::new(None), depth: Cell::new(0),
            job_head: Cell::new(0), draining: Cell::new(false),
        };
        cx.initialize_realm()?;
        Ok(cx)
    }

    fn initialize_realm(&self) -> JsResult<()> {
        self.set_intrinsic(Intrinsic::ObjectPrototype, self.object_with_prototype(Value::null())?)?;
        let global = self.object()?;
        let realm = self.realm().borrow().expect("the context roots trace the active realm");
        realm.global.set(global);
        realm.global_this.set(global);
        self.poll()
    }

    pub fn new_realm(&self) -> JsResult<Gc<Realm>> {
        let realm = self.heap.try_alloc(Realm::new(Value::undefined(), Value::undefined(), self.list(), Value::undefined()))?;
        self.in_realm(realm, || self.initialize_realm())?;
        Ok(realm)
    }

    pub fn in_realm<T>(&self, realm: Gc<Realm>, run: impl FnOnce() -> JsResult<T>) -> JsResult<T> {
        let previous = self.realm();
        let _pin = previous.borrow().expect("the context roots trace the active realm");
        let _next = realm.borrow().ok_or_else(|| self.type_error("Realm expected"))?;
        self.roots.realm.set(realm);
        let result = run();
        self.roots.realm.set(previous);
        self.poll()?;
        result
    }

    pub fn realm(&self) -> Gc<Realm> { self.roots.realm.get() }
    pub fn global(&self) -> Value { self.realm().borrow().map_or(Value::undefined(), |r| r.global.get()) }
    pub fn global_this(&self) -> Value { self.realm().borrow().map_or(Value::undefined(), |r| r.global_this.get()) }
    pub fn heap(&self) -> &Heap { &self.heap }
    pub fn list(&self) -> List { self.heap.list() }
    pub fn state(&self) -> Value { self.roots.embedder.get() }
    pub fn set_state(&self, value: Value) { self.roots.embedder.set(value); }
    pub fn set_hooks(&self, hooks: Hooks) { self.hooks.set(hooks); }
    pub fn hooks(&self) -> Hooks { self.hooks.get() }

    pub fn intrinsic(&self, id: Intrinsic) -> Value {
        self.realm().borrow().and_then(|r| r.intrinsics.get().get(id as usize)).unwrap_or(Value::undefined())
    }

    pub fn set_intrinsic(&self, id: Intrinsic, value: Value) -> JsResult<()> {
        self.store_at(self.realm().borrow().expect("the context roots trace the active realm").intrinsics.get(), id as usize, value)
    }

    fn store_at(&self, slots: Slots, index: usize, value: Value) -> JsResult<()> {
        while slots.len() <= index {
            self.poll()?;
            slots.push(&self.heap, Value::undefined())?;
        }
        slots.set(index, value);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
