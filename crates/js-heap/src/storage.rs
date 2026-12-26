use crate::{Gc, Heap, Limit, Plain, Trace, Tracer, Value};
use std::{
    alloc::Layout,
    cell::{Cell, RefCell},
    marker::PhantomData,
    ptr::NonNull,
};

struct Storage<T, const FROZEN: bool = false> {
    data: NonNull<Cell<T>>,
    len: Cell<usize>,
    capacity: usize,
}

impl<T: Copy, const FROZEN: bool> Storage<T, FROZEN> {
    fn layout(capacity: usize) -> Option<(Layout, usize)> {
        let entries = Layout::array::<Cell<T>>(capacity).ok()?;
        let (layout, offset) = Layout::new::<Self>().extend(entries).ok()?;
        Some((layout.pad_to_align(), offset))
    }

    fn entries(&self) -> &[Cell<T>] {
        // SAFETY: len is the initialized prefix of this allocation's tail.
        unsafe { std::slice::from_raw_parts(self.data.as_ptr(), self.len.get()) }
    }

    fn append(&self, value: T) {
        let index = self.len.get();
        assert!(index < self.capacity);
        // SAFETY: the next entry is inside the uninitialized tail.
        unsafe { self.data.add(index).write(Cell::new(value)); }
        self.len.set(index + 1);
    }
}

// SAFETY: entries visits exactly the initialized tail, the only place that
// holds managed edges. The data pointer stays within the same allocation.
unsafe impl<T: Trace + Copy, const FROZEN: bool> Trace for Storage<T, FROZEN> {
    fn trace(&self, tracer: &mut Tracer<'_>) {
        for item in self.entries() { item.get().trace(tracer); }
    }
}

impl Heap {
    fn storage<T: Trace + Copy, const FROZEN: bool>(&self, capacity: usize, extra: &dyn Trace) -> Result<Gc<Storage<T, FROZEN>>, Limit> {
        let (layout, offset) = Storage::<T, FROZEN>::layout(capacity).ok_or_else(|| self.fail())?;
        self.reserve(layout.size(), extra, true)?;
        Ok(self.insert(layout, layout.size(), |pointer| Storage {
            // SAFETY: Layout::extend returned this aligned tail offset.
            data: unsafe { pointer.add(offset).cast() },
            len: Cell::new(0),
            capacity,
        }))
    }

    pub fn list(&self) -> List<Value> { self.list_of() }

    pub fn list_of<T: Trace + Copy>(&self) -> List<T> {
        List(self.alloc(Head(Cell::new(None))))
    }

    /// # Errors
    /// Returns a memory stop if the immutable copy cannot fit.
    pub fn flat<T: Trace + Plain + Copy>(&self, input: &[T]) -> Result<Flat<T>, Limit> {
        let storage = self.storage(input.len(), &())?;
        let lease = storage.borrow().unwrap();
        for item in input { lease.append(*item); }
        Ok(Flat(storage))
    }

    /// # Errors
    /// Returns a memory stop for unrepresentable lengths or insufficient space.
    pub fn bytes(&self, len: usize) -> Result<Gc<Bytes>, Limit> {
        Layout::array::<u8>(len).map_err(|_| self.fail())?;
        let charge = len.checked_add(size_of::<Bytes>()).ok_or_else(|| self.fail())?;
        self.reserve(charge, &(), true)?;
        Ok(self.insert(Layout::new::<Bytes>(), charge, |_| Bytes(RefCell::new(vec![0; len]))))
    }

    pub fn weak<T: Trace>(&self, target: Gc<T>) -> Weak<T> {
        let pair = self.keep::<T>(target.into()).map(|gc| (gc.into(), Value::undefined()));
        Weak(self.alloc(WeakSlot(Cell::new(pair))), PhantomData)
    }

    pub fn weak_table<K, V>(&self) -> WeakTable<K, V> {
        WeakTable(self.list_of(), PhantomData)
    }
}

struct Head<T>(Cell<Option<Gc<Storage<T>>>>);

// SAFETY: the optional storage address is the head's only edge.
unsafe impl<T: Trace + Copy> Trace for Head<T> {
    fn trace(&self, tracer: &mut Tracer<'_>) { self.0.get().trace(tracer); }
}

#[derive(Debug, Clone, Copy)]
pub struct List<T = Value>(Gc<Head<T>>);

pub type Slots = List<Value>;

// SAFETY: tracing the head reaches the current storage and its elements.
unsafe impl<T: Trace + Copy> Trace for List<T> {
    fn trace(&self, tracer: &mut Tracer<'_>) { self.0.trace(tracer); }
}

impl<T: Trace + Copy> List<T> {
    fn storage(self) -> Option<crate::Lease<Storage<T>>> { self.0.borrow()?.0.get()?.borrow() }

    pub fn len(self) -> usize { self.storage().map_or(0, |s| s.len.get()) }
    pub fn is_empty(self) -> bool { self.len() == 0 }

    pub fn get(self, index: usize) -> Option<T> {
        Some(self.storage()?.entries().get(index)?.get())
    }

    pub fn set(self, index: usize, value: T) -> bool {
        if let Some(storage) = self.storage()
            && let Some(entry) = storage.entries().get(index)
        {
            entry.set(value);
            return true;
        }
        false
    }

    pub fn truncate(self, length: usize) {
        if let Some(storage) = self.storage() {
            storage.len.set(storage.len.get().min(length));
        }
    }

    /// # Errors
    /// Returns a memory stop if growth would exceed the limit.
    ///
    /// # Panics
    /// Panics if called on a list hidden from the collector.
    pub fn push(self, heap: &Heap, value: T) -> Result<(), Limit> {
        let head = self.0.borrow().expect("the list must remain rooted");
        loop {
            let len = self.len();
            if let Some(old) = self.storage()
                && len < old.capacity
            {
                old.append(value);
                return Ok(());
            }
            let capacity = len.checked_mul(2).ok_or_else(|| heap.fail())?.max(4);
            let next = heap.storage(capacity, &value)?;
            let buffer = next.borrow().unwrap();
            if let Some(current) = self.storage() {
                if current.len.get() >= capacity { continue; }
                for item in current.entries() { buffer.append(item.get()); }
            }
            buffer.append(value);
            head.0.set(Some(next));
            return Ok(());
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Flat<T>(Gc<Storage<T, true>>);

// SAFETY: the storage cell is the sole edge, even when all elements are plain.
unsafe impl<T: Trace + Copy + Plain> Trace for Flat<T> {
    fn trace(&self, tracer: &mut Tracer<'_>) { self.0.trace(tracer); }
}

impl<T: Trace + Copy + Plain> Flat<T> {
    pub fn with<R>(self, read: impl FnOnce(&[T]) -> R) -> Option<R> {
        let lease = self.0.borrow()?;
        // SAFETY: Flat has no mutation API. The lease pins the entire tail
        // throughout the callback, including nested calls into the heap.
        Some(read(unsafe { std::slice::from_raw_parts(lease.data.as_ptr().cast(), lease.len.get()) }))
    }
}

#[derive(Debug)]
pub struct Bytes(RefCell<Vec<u8>>);

// SAFETY: the external byte array cannot hold a typed managed reference.
unsafe impl Trace for Bytes {
    fn trace(&self, _: &mut Tracer<'_>) {}
}

impl Bytes {
    pub fn len(&self) -> usize { self.0.borrow().len() }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    pub fn read(&self, offset: usize, out: &mut [u8]) -> bool {
        let bytes = self.0.borrow();
        let Some(src) = bytes.get(offset..offset.saturating_add(out.len())) else { return false; };
        out.copy_from_slice(src);
        true
    }

    pub fn write(&self, offset: usize, input: &[u8]) -> bool {
        let mut bytes = self.0.borrow_mut();
        let Some(dst) = bytes.get_mut(offset..offset.saturating_add(input.len())) else { return false; };
        dst.copy_from_slice(input);
        true
    }
}

pub(crate) struct WeakSlot(pub Cell<Option<(Value, Value)>>);

// SAFETY: neither entry is unconditionally strong. Tracer::finish marks
// values for live keys to a fixed point and clears dead pairs before sweep.
unsafe impl Trace for WeakSlot {
    fn trace(&self, _: &mut Tracer<'_>) {}
}

#[derive(Debug)]
pub struct Weak<T>(Gc<WeakSlot>, PhantomData<fn(T) -> T>);

impl<T> Copy for Weak<T> {}
impl<T> Clone for Weak<T> { fn clone(&self) -> Self { *self } }

// SAFETY: the only strong edge is the slot. Its target is handled by the collector.
unsafe impl<T: 'static> Trace for Weak<T> {
    fn trace(&self, tracer: &mut Tracer<'_>) { self.0.trace(tracer); }
}

impl<T: Trace> Weak<T> {
    pub fn get(self, heap: &Heap) -> Option<Gc<T>> {
        let (target, _) = self.0.borrow()?.0.get()?;
        heap.keep(target)
    }
}

impl<T: Trace> TryFrom<Value> for Gc<T> {
    type Error = Value;
    fn try_from(value: Value) -> Result<Self, Self::Error> { value.downcast().ok_or(value) }
}

#[derive(Debug)]
pub struct WeakTable<K, V>(List<Gc<WeakSlot>>, PhantomData<*mut (K, V)>);

impl<K, V> Copy for WeakTable<K, V> {}
impl<K, V> Clone for WeakTable<K, V> { fn clone(&self) -> Self { *self } }

// SAFETY: the list strongly retains every slot. Each slot handles its weak pair.
unsafe impl<K: 'static, V: 'static> Trace for WeakTable<K, V> {
    fn trace(&self, tracer: &mut Tracer<'_>) { self.0.trace(tracer); }
}

impl<K: Trace, V: Into<Value> + TryFrom<Value>> WeakTable<K, V> {
    pub fn get(self, key: Gc<K>) -> Option<V> {
        for index in 0..self.0.len() {
            if let Some((k, v)) = self.0.get(index)?.borrow()?.0.get()
                && k.same_bits(key.into())
            {
                return v.try_into().ok();
            }
        }
        None
    }

    /// # Errors
    /// Returns a memory stop if the table cannot grow.
    pub fn insert(self, heap: &Heap, key: Gc<K>, value: V) -> Result<(), Limit> {
        let pair = Some((key.into(), value.into()));
        let mut free = None;
        for index in 0..self.0.len() {
            let Some(slot) = self.0.get(index).and_then(Gc::borrow) else { continue; };
            match slot.0.get() {
                Some((k, _)) if k.same_bits(key.into()) => { slot.0.set(pair); return Ok(()); }
                None => free = Some(slot),
                _ => {}
            }
        }
        if let Some(slot) = free {
            slot.0.set(pair);
            return Ok(());
        }
        self.0.push(heap, heap.alloc(WeakSlot(Cell::new(pair))))
    }
}
