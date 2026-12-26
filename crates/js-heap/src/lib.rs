//! Tagged JavaScript values and a non-moving heap for one agent.
//!
//! ```
//! #![deny(unsafe_code)]
//! use js_heap::{Heap, Value, cell};
//! cell! { struct Pair { left: Value, right: Value } }
//! let heap = Heap::new(1 << 20, true);
//! let cell = heap.try_alloc(Pair::new(Value::null(), Value::bool(true)))?;
//! heap.collect();
//! assert_eq!(cell.borrow().and_then(|p| p.right.get().as_bool()), Some(true));
//! # Ok::<(), js_heap::Limit>(())
//! ```

#![feature(auto_traits, negative_impls)]
#![allow(unsafe_code)]

mod arena;
mod collector;
mod stack;
mod storage;
mod value;

use std::{
    any::TypeId,
    cell::RefCell,
    marker::PhantomData,
    ops::Deref,
    rc::Rc,
};

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use arena::Allocation;
#[doc(inline)]
pub use collector::{Heap, Limit, Registers, Tracer};
#[doc(inline)]
pub use storage::{Bytes, Flat, List, Slots, Weak, WeakTable};
#[doc(inline)]
pub use value::{Key, Value};

/// A stop request shared between an agent and its embedder.
#[derive(Clone, Debug, Default)]
pub struct TerminationFlag(Arc<AtomicBool>);

impl TerminationFlag {
    pub fn new() -> Self { Self::default() }
    pub fn request(&self) { self.0.store(true, Ordering::Relaxed); }
    pub fn requested(&self) -> bool { self.0.load(Ordering::Relaxed) }
    pub fn clear(&self) { self.0.store(false, Ordering::Relaxed); }

    /// Returns the shared stop bit for host signal registration.
    /// Storing `true` requests termination on every clone.
    pub fn into_atomic(self) -> Arc<AtomicBool> { self.0 }
}

/// The collector skips `Buf` and `Shared` contents. The pinned nightly's custom
/// auto traits propagate `Plain` through nested fields, and negative impls
/// exclude managed handles even when represented as integers. Remove both
/// feature gates once stable Rust can enforce the same transitive exclusion.
///
/// ```compile_fail
/// struct Hidden(Option<[js_heap::Gc<u32>; 2]>);
/// let _ = js_heap::Shared::new(Hidden(None));
/// ```
///
/// # Safety
/// Implementors must contain no references into the managed heap.
pub unsafe auto trait Plain {}

/// # Safety
/// Trace all strong fields without allocating or running user code. A matching
/// type must be a valid shared view at offset zero, including its alignment.
/// Outside this crate only the cell macro may supply this implementation.
pub unsafe trait Trace: 'static {
    fn trace(&self, tracer: &mut Tracer<'_>);

    #[doc(hidden)]
    fn matches(id: TypeId) -> bool where Self: Sized { id == TypeId::of::<Self>() }
}

macro_rules! scalars {
    ($($ty:ty),*) => { $(
        // SAFETY: these scalar types have no managed edges and match only themselves.
        unsafe impl Trace for $ty {
            fn trace(&self, _: &mut Tracer<'_>) {}
        }
    )* };
}

scalars!((), bool, u8, u16, u32, u64, usize, i8, i16, i32, i64, isize, f32, f64);

// SAFETY: the active payload contains every possible edge and supplies its own trace.
unsafe impl<T: Trace> Trace for Option<T> {
    fn trace(&self, tracer: &mut Tracer<'_>) {
        if let Some(value) = self { value.trace(tracer); }
    }
}

// SAFETY: every element is initialized and visited through its Trace implementation.
unsafe impl<T: Trace, const N: usize> Trace for [T; N] {
    fn trace(&self, tracer: &mut Tracer<'_>) {
        for item in self { item.trace(tracer); }
    }
}

/// A thread-local address. Only a lease permits access to the allocation.
///
/// ```compile_fail
/// fn send<T: Send>() {}
/// send::<js_heap::Gc<u32>>();
/// ```
#[repr(transparent)]
pub struct Gc<T> {
    address: usize,
    marker: PhantomData<*mut T>,
}

impl<T> std::fmt::Debug for Gc<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Gc").field(&self.address).finish()
    }
}

impl<T> Copy for Gc<T> {}
impl<T> Clone for Gc<T> {
    fn clone(&self) -> Self { *self }
}

impl<T> !Plain for Gc<T> {}

impl<T: Trace> Gc<T> {
    fn new(address: usize) -> Self { Self { address, marker: PhantomData } }

    fn checked(address: usize) -> Option<Self> {
        collector::lookup::<T>(address).map(|_| Self::new(address))
    }

    /// Returns None for a dead address or an incompatible replacement.
    /// Hidden, unrooted addresses can alias a later cell of the same type.
    pub fn borrow(self) -> Option<Lease<T>> {
        Some(Lease { allocation: collector::lookup::<T>(self.address)?, marker: PhantomData })
    }

    pub fn upcast(self) -> Gc<T::Base> where T: Derived { Gc::new(self.address) }
}

// SAFETY: the sole edge is the cell address. Marking checks it against live records.
unsafe impl<T: Trace> Trace for Gc<T> {
    fn trace(&self, tracer: &mut Tracer<'_>) { tracer.mark(self.address); }
}

pub trait Derived: Trace {
    type Base: Trace;
}

pub struct Lease<T> {
    allocation: Rc<Allocation>,
    marker: PhantomData<fn(T) -> T>,
}

impl<T> std::fmt::Debug for Lease<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Lease").field(&self.allocation.pointer).finish()
    }
}

impl<T> !Plain for Lease<T> {}

impl<T> Deref for Lease<T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: lookup verified the type, and this Rc owns the allocation
        // and its block even if the thread's heap has already been destroyed.
        unsafe { self.allocation.pointer.cast::<T>().as_ref() }
    }
}

#[derive(Debug)]
pub struct Field<T: Trace>(RefCell<T>);

impl<T: Trace> Field<T> {
    pub fn new(value: T) -> Self { Self(RefCell::new(value)) }
    pub fn set(&self, value: T) { self.0.replace(value); }
    pub fn get(&self) -> T where T: Clone { self.0.borrow().clone() }

    #[doc(hidden)]
    pub fn trace(&self, tracer: &mut Tracer<'_>) { self.0.borrow().trace(tracer); }
}

/// ```compile_fail
/// js_heap::cell! { struct Node { x: u32 } }
/// impl Drop for Node { fn drop(&mut self) {} }
/// ```
/// ```compile_fail
/// js_heap::cell! { struct Node { x: js_heap::Buf<u8> } }
/// ```
#[macro_export]
macro_rules! cell {
    ($vis:vis struct $name:ident $( : $base:ty )? {
        $($fv:vis $field:ident : $ty:ty),* $(,)?
    }) => {
        #[repr(C)]
        $vis struct $name {
            $(pub base: $base,)?
            $($fv $field: $crate::Field<$ty>,)*
        }

        impl $name {
            $vis fn new($(base: $base,)? $($field: $ty),*) -> Self {
                Self {
                    $(base: { let value: $base = base; value },)?
                    $($field: $crate::Field::new($field),)*
                }
            }
        }

        const _: () = {
            #[expect(dead_code, reason = "overlapping impls reject a cell with Drop")]
            trait NoDrop {}
            #[expect(drop_bounds, reason = "overlap only with explicit Drop")]
            impl<T: ::core::ops::Drop> NoDrop for T {}
            impl NoDrop for $name {}
        };

        $(impl $crate::Derived for $name { type Base = $base; })?

        // SAFETY: the same declarations generate all fields and tracing calls.
        // repr(C) puts the base first with its required alignment. Only Self and
        // the base's own offset-zero views can satisfy matches.
        unsafe impl $crate::Trace for $name {
            fn trace(&self, tracer: &mut $crate::Tracer<'_>) {
                $(<$base as $crate::Trace>::trace(&self.base, tracer);)?
                $(self.$field.trace(tracer);)*
            }

            fn matches(id: ::core::any::TypeId) -> bool {
                id == ::core::any::TypeId::of::<Self>()
                    $(|| <$base as $crate::Trace>::matches(id))?
            }
        }
    };
}

/// ```compile_fail
/// let _ = js_heap::Buf::<js_heap::Value>::new();
/// ```
#[derive(Debug, Default)]
pub struct Buf<T: Plain>(Vec<T>);

impl<T: Plain> Buf<T> {
    pub fn new() -> Self { Self(Vec::new()) }
    pub fn push(&mut self, value: T) { self.0.push(value); }
    pub fn as_slice(&self) -> &[T] { &self.0 }
}

#[derive(Debug)]
pub struct Shared<T: Plain>(Rc<T>);

impl<T: Plain> Shared<T> {
    pub fn new(value: T) -> Self { Self(Rc::new(value)) }
    pub fn get(&self) -> Rc<T> { self.0.clone() }
}

impl<T: Plain> Clone for Shared<T> {
    fn clone(&self) -> Self { Self(self.get()) }
}

// SAFETY: Plain excludes managed edges from the counted payload.
unsafe impl<T: Plain + 'static> Trace for Shared<T> {
    fn trace(&self, _: &mut Tracer<'_>) {}
}

#[cfg(test)]
mod tests;
