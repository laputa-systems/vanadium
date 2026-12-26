use crate::{Trace, Tracer, value::ADDRESS};
use std::{
    alloc::{Layout, alloc, dealloc, handle_alloc_error},
    any::TypeId,
    cell::Cell,
    collections::{BTreeMap, HashMap},
    ptr::NonNull,
    rc::Rc,
};

const BLOCK: usize = 64 * 1024;

struct Block {
    pointer: NonNull<u8>,
    layout: Layout,
    live: Cell<usize>,
}

impl Block {
    fn new(layout: Layout) -> Rc<Self> {
        // SAFETY: all block layouts are nonempty.
        let pointer = NonNull::new(unsafe { alloc(layout) }).unwrap_or_else(|| handle_alloc_error(layout));
        let address = pointer.as_ptr().expose_provenance();
        assert!(address + layout.size() <= ADDRESS as usize);
        Rc::new(Self { pointer, layout, live: Cell::new(0) })
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: this is the last owner of the original, unmodified allocation.
        unsafe { dealloc(self.pointer.as_ptr(), self.layout); }
    }
}

pub(crate) struct Allocation {
    pub pointer: NonNull<u8>,
    pub layout: Layout,
    pub charge: usize,
    block: Rc<Block>,
    pub marked: Cell<bool>,
    pub kept: Cell<bool>,
    pub matches: fn(TypeId) -> bool,
    trace: unsafe fn(NonNull<u8>, &mut Tracer<'_>),
    destroy: unsafe fn(NonNull<u8>),
}

impl Allocation {
    pub fn trace(&self, tracer: &mut Tracer<'_>) {
        // SAFETY: insert installed both the value and trace function for T.
        unsafe { (self.trace)(self.pointer, tracer); }
    }
}

impl Drop for Allocation {
    fn drop(&mut self) {
        // SAFETY: only the last owner runs the destructor, before slot reuse.
        unsafe { (self.destroy)(self.pointer); }
        self.block.live.set(self.block.live.get() - 1);
    }
}

#[derive(Default)]
struct Pool {
    current: Option<Rc<Block>>,
    next: usize,
    free: Vec<(Rc<Block>, NonNull<u8>)>,
}

impl Pool {
    fn take(&mut self, layout: Layout) -> (Rc<Block>, NonNull<u8>) {
        if let Some(slot) = self.free.pop() { return slot; }
        if self.next + layout.size() > BLOCK { self.current = None; }
        let block = self.current.get_or_insert_with(|| {
            self.next = 0;
            Block::new(Layout::from_size_align(BLOCK, BLOCK).unwrap())
        });
        // SAFETY: each slot size is padded to its alignment, within this block.
        let pointer = unsafe { block.pointer.add(self.next) };
        self.next += layout.size();
        (block.clone(), pointer)
    }
}

#[derive(Default)]
pub(crate) struct Arena {
    pools: HashMap<Layout, Pool>,
    pub records: BTreeMap<usize, Rc<Allocation>>,
    pub used: usize,
}

impl Arena {
    pub(crate) fn allocated(&self) -> usize {
        // Records are ordered by slot address. Blocks are disjoint, so even
        // when the first slot is free, all survivors in a block are adjacent.
        // After trim every retained block has at least one such record.
        let mut previous = None;
        let mut bytes = 0;
        for record in self.records.values() {
            if previous != Some(record.block.pointer) {
                bytes += record.block.layout.size();
                previous = Some(record.block.pointer);
            }
            // The slot itself is already included in the backing block.
            bytes += record.charge - record.layout.size();
        }
        bytes
    }

    pub fn insert<T: Trace>(&mut self, layout: Layout, charge: usize, init: impl FnOnce(NonNull<u8>) -> T) -> usize {
        let (block, pointer) = if layout.size() > BLOCK / 2 {
            let block = Block::new(layout);
            let pointer = block.pointer;
            (block, pointer)
        } else {
            self.pools.entry(layout).or_default().take(layout)
        };
        let value = init(pointer);
        block.live.set(block.live.get() + 1);
        // SAFETY: the slot is empty, aligned for T and large enough for it.
        unsafe { pointer.cast::<T>().write(value); }
        let address = pointer.as_ptr().addr();
        let record = Allocation {
            pointer,
            layout,
            charge,
            block,
            marked: Cell::new(false),
            kept: Cell::new(false),
            matches: T::matches,
            // SAFETY: these callbacks are private and paired with the T above.
            trace: |p, t| unsafe { p.cast::<T>().as_ref().trace(t) },
            // SAFETY: the paired callback owns the initialized slot on final release.
            destroy: |p| unsafe { p.cast::<T>().drop_in_place() },
        };
        self.records.insert(address, Rc::new(record));
        self.used += charge;
        address
    }

    pub fn sweep(&mut self) -> Vec<Rc<Allocation>> {
        let mut dead = Vec::new();
        self.records.retain(|_, record| {
            if record.marked.replace(false) { return true; }
            self.used -= record.charge;
            dead.push(record.clone());
            false
        });
        dead
    }

    pub fn trim(&mut self) {
        self.pools.retain(|_, pool| {
            if pool.current.as_ref().is_some_and(|block| block.live.get() == 0) {
                pool.current = None;
                pool.next = 0;
            }
            pool.free.retain(|(block, _)| block.live.get() > 0);
            pool.current.is_some() || !pool.free.is_empty()
        });
    }

    pub fn recycle(&mut self, layout: Layout, slot: Slot) {
        if layout.size() <= BLOCK / 2 {
            self.pools.entry(layout).or_default().free.push((slot.0, slot.1));
        }
    }
}

pub(crate) struct Slot(Rc<Block>, NonNull<u8>);

pub(crate) fn release(record: Rc<Allocation>, stress: bool) -> (Layout, Slot) {
    let record = Rc::into_inner(record).expect("a lease was missed");
    let slot = Slot(record.block.clone(), record.pointer);
    let layout = record.layout;
    drop(record);
    if stress {
        // SAFETY: value destruction finished and the slot is still private.
        unsafe { slot.1.as_ptr().write_bytes(0xa5, layout.size()); }
    }
    (layout, slot)
}
