use std::{
    alloc::Layout,
    any::TypeId,
    cell::{Cell, OnceCell, RefCell},
    collections::BTreeMap,
    ptr::NonNull,
    rc::Rc,
};

use crate::{
    Gc, List, Trace, Value,
    arena::{self, Allocation, Arena},
    stack, storage::WeakSlot, value::ADDRESS,
};

thread_local! {
    static OWNER: OnceCell<Rc<Inner>> = const { OnceCell::new() };
}

pub(crate) fn lookup<T: Trace>(address: usize) -> Option<Rc<Allocation>> {
    OWNER.try_with(|owner| {
        let arena = owner.get()?.arena.borrow();
        let record = arena.records.get(&address)?;
        (record.matches)(TypeId::of::<T>()).then(|| record.clone())
    }).ok().flatten()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limit;

impl std::fmt::Display for Limit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JavaScript heap limit exceeded")
    }
}

impl std::error::Error for Limit {}

struct Inner {
    stack: stack::Bounds,
    arena: RefCell<Arena>,
    registers: Registers,
    embedder: Cell<Value>,
    jobs: OnceCell<List<Value>>,
    limit: usize,
    next_gc: Cell<usize>,
    pending: Cell<bool>,
    stress: bool,
}

pub struct Heap(Rc<Inner>);

impl Heap {
    /// Call once on this thread before closing the sandbox.
    ///
    /// # Panics
    /// Panics on a second call or if the native stack bounds are unavailable.
    pub fn new(limit: usize, stress: bool) -> Self {
        OWNER.with(|owner| {
            assert!(owner.get().is_none(), "one context per thread");
            let inner = Rc::new(Inner {
                stack: stack::bounds(),
                arena: RefCell::default(),
                registers: Registers::new(),
                embedder: Cell::new(Value::undefined()),
                jobs: OnceCell::new(),
                limit,
                next_gc: Cell::new(limit.min(1024 * 1024)),
                pending: Cell::new(false),
                stress,
            });
            assert!(owner.set(inner.clone()).is_ok());
            Self(inner)
        })
    }

    /// Whether the current native stack has at least `reserve` bytes below its pointer.
    pub fn has_stack_space(&self, reserve: usize) -> bool { self.0.stack.has_space(reserve) }

    pub fn registers(&self) -> &Registers { &self.0.registers }
    pub fn jobs(&self) -> List<Value> { *self.0.jobs.get_or_init(|| self.list()) }
    pub fn set_embedder(&self, value: Value) { self.0.embedder.set(value); }
    pub fn embedder(&self) -> Value { self.0.embedder.get() }
    pub fn end_job(&self) {
        for record in self.0.arena.borrow().records.values() { record.kept.set(false); }
    }

    pub(crate) fn keep<T: Trace>(&self, target: Value) -> Option<Gc<T>> {
        let address = target.address()?;
        let arena = self.0.arena.borrow();
        let record = arena.records.get(&address)?;
        if !(record.matches)(TypeId::of::<T>()) { return None; }
        record.kept.set(true);
        Some(Gc::new(address))
    }

    pub fn limit_pending(&self) -> bool { self.0.pending.get() }
    pub fn take_limit(&self) -> bool { self.0.pending.replace(false) }
    /// Current charge against the heap limit, including uncollected garbage.
    pub fn used(&self) -> usize { self.0.arena.borrow().used }

    /// Bytes of arena backing storage plus charged out-of-line data.
    ///
    /// Includes unused slots in retained blocks, so this can exceed both
    /// [Self::used] and the heap limit. Excludes bookkeeping and allocator
    /// overhead. This is independent of process resident memory.
    ///
    /// Walks allocation records without collecting or allocating.
    ///
    /// ```
    /// let heap = js_heap::Heap::new(1024, false);
    /// let value = heap.alloc(7u32);
    /// assert_eq!(heap.used(), 4);
    /// assert!(heap.allocated() >= heap.used());
    /// assert_eq!(*value.borrow().unwrap(), 7);
    /// ```
    pub fn allocated(&self) -> usize { self.0.arena.borrow().allocated() }

    pub fn alloc<T: Trace>(&self, value: T) -> Gc<T> {
        let layout = layout_of::<T>();
        self.reserve(layout.size(), &value, false).expect("ordinary allocation");
        self.insert(layout, layout.size(), |_| value)
    }

    /// # Errors
    /// Returns a pending memory stop if collection does not free enough space.
    pub fn try_alloc<T: Trace>(&self, value: T) -> Result<Gc<T>, Limit> {
        let layout = layout_of::<T>();
        self.reserve(layout.size(), &value, true)?;
        Ok(self.insert(layout, layout.size(), |_| value))
    }

    pub(crate) fn insert<T: Trace>(&self, layout: Layout, charge: usize, init: impl FnOnce(NonNull<u8>) -> T) -> Gc<T> {
        assert!(layout.size() >= size_of::<T>() && layout.align() >= align_of::<T>());
        Gc::new(self.0.arena.borrow_mut().insert(layout, charge, init))
    }

    pub(crate) fn fail(&self) -> Limit {
        self.0.pending.set(true);
        Limit
    }

    pub(crate) fn reserve(&self, size: usize, extra: &dyn Trace, fallible: bool) -> Result<(), Limit> {
        if self.0.stress || self.used().saturating_add(size) > self.0.next_gc.get() {
            self.collect_with(extra, true);
        }
        let total = self.used().saturating_add(size);
        if total > self.0.limit {
            let error = self.fail();
            if fallible { return Err(error); }
            if total > self.0.limit.saturating_add(16 * 1024 * 1024) {
                std::alloc::handle_alloc_error(Layout::array::<u8>(size).unwrap());
            }
        }
        Ok(())
    }

    pub fn collect(&self) { self.collect_with(&(), true); }

    pub(crate) fn collect_with(&self, extra: &dyn Trace, scan: bool) {
        let mut arena = self.0.arena.borrow_mut();
        let mut tracer = Tracer {
            records: &arena.records,
            pending: Vec::new(),
            weak: Vec::new(),
        };
        if scan { stack::scan(self.0.stack, || tracer.candidates()); }
        for record in arena.records.values() {
            if record.kept.get() || Rc::strong_count(record) > 1 { tracer.enqueue(record); }
        }
        extra.trace(&mut tracer);
        self.embedder().trace(&mut tracer);
        if let Some(jobs) = self.0.jobs.get() { jobs.trace(&mut tracer); }
        let registers = self.registers();
        for slot in &registers.slots[..registers.top.get()] { slot.get().trace(&mut tracer); }
        tracer.finish();
        let dead = arena.sweep();
        self.0.next_gc.set(self.0.limit.min(arena.used.saturating_mul(2).max(64 * 1024)));
        drop(arena);
        for record in dead {
            let (layout, slot) = arena::release(record, self.0.stress);
            self.0.arena.borrow_mut().recycle(layout, slot);
        }
        self.0.arena.borrow_mut().trim();
    }
}

fn layout_of<T>() -> Layout {
    Layout::from_size_align(size_of::<T>().max(1), align_of::<T>()).unwrap().pad_to_align()
}

pub struct Tracer<'a> {
    records: &'a BTreeMap<usize, Rc<Allocation>>,
    pending: Vec<&'a Allocation>,
    weak: Vec<&'a WeakSlot>,
}

impl<'a> Tracer<'a> {
    pub(crate) fn mark(&mut self, address: usize) {
        if let Some(record) = self.records.get(&address) { self.enqueue(record); }
    }

    fn enqueue(&mut self, record: &'a Allocation) {
        if !record.marked.replace(true) { self.pending.push(record); }
    }

    fn candidates(&mut self) -> Option<impl FnMut(usize) + '_> {
        let (&low, _) = self.records.first_key_value()?;
        let (&last, record) = self.records.last_key_value()?;
        let high = last + record.layout.size();
        Some(move |word| {
            let address = word & ADDRESS as usize;
            if address < low || address > high { return; }
            let mut before = self.records.range(..=address).rev();
            if let Some((&start, record)) = before.next()
                && address - start <= record.layout.size()
            {
                self.enqueue(record);
                if start == address
                    && let Some((&previous, neighbor)) = before.next()
                    && address - previous == neighbor.layout.size()
                {
                    self.enqueue(neighbor);
                }
            }
        })
    }

    fn live(&self, key: Value) -> bool {
        key.address().and_then(|a| self.records.get(&a)).is_some_and(|r| r.marked.get())
    }

    fn finish(mut self) {
        loop {
            while let Some(record) = self.pending.pop() {
                if (record.matches)(TypeId::of::<WeakSlot>()) {
                    // SAFETY: type checked above; records are immutable until sweep.
                    self.weak.push(unsafe { record.pointer.cast::<WeakSlot>().as_ref() });
                }
                record.trace(&mut self);
            }
            for i in 0..self.weak.len() {
                if let Some((key, value)) = self.weak[i].0.get()
                    && self.live(key)
                {
                    value.trace(&mut self);
                }
            }
            if self.pending.is_empty() { break; }
        }
        for slot in &self.weak {
            if let Some((key, _)) = slot.0.get()
                && !self.live(key)
            {
                slot.0.set(None);
            }
        }
    }
}

pub struct Registers {
    slots: Box<[Cell<Value>]>,
    top: Cell<usize>,
}

impl Registers {
    fn new() -> Self {
        Self { slots: vec![Cell::new(Value::undefined()); 65536].into(), top: Cell::new(0) }
    }

    pub fn top(&self) -> usize { self.top.get() }

    pub fn push_frame(&self, count: usize) -> Option<usize> {
        let base = self.top();
        let end = base.checked_add(count)?;
        for slot in self.slots.get(base..end)? { slot.set(Value::undefined()); }
        self.top.set(end);
        Some(base)
    }

    pub fn truncate(&self, top: usize) { self.top.set(top.min(self.top())); }

    pub fn get(&self, index: usize) -> Value {
        if index < self.top() { self.slots[index].get() } else { Value::undefined() }
    }

    pub fn set(&self, index: usize, value: Value) -> bool {
        if index >= self.top() { return false; }
        self.slots[index].set(value);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_candidates_match_closed_cell_intervals() {
        let heap = Heap::new(1024, false);
        let cells = [0u64, 1, 2, 3].map(|value| heap.alloc(value));
        let start = cells[0].address;
        let width = size_of::<u64>();
        for (index, cell) in cells.iter().enumerate() {
            assert_eq!(cell.address, start + index * width);
        }
        heap.collect_with(&[cells[0], cells[1], cells[3]], false);
        let arena = heap.0.arena.borrow();
        let mut tracer = Tracer {
            records: &arena.records,
            pending: Vec::new(),
            weak: Vec::new(),
        };
        assert_eq!(tracer.records.len(), 3);
        let mut visit = tracer.candidates().unwrap();
        for address in start - 1..=start + cells.len() * width + 1 {
            for tag in [0, 0x7ffa_0000_0000_0000] {
                visit(address | tag);
                for (&base, record) in &arena.records {
                    assert_eq!(
                        record.marked.replace(false),
                        (base..=base + width).contains(&address),
                        "candidate {address:#x} with tag {tag:#x}, cell {base:#x}"
                    );
                }
            }
        }
    }
}
