use super::*;
use std::{cell::OnceCell, hint::black_box};

fn heap() -> Heap { Heap::new(8 * 1024 * 1024, true) }

cell! { struct Object { x: Value } }
cell! { struct Child: Object { n: u32 } }
cell! { struct Grandchild: Child { other: Option<Gc<Object>> } }

#[test]
fn termination_flag_shares_state_and_releases_the_last_owner() {
    fn cross_thread<T: Send + Sync>() {}
    cross_thread::<TerminationFlag>();
    let agent = TerminationFlag::new();
    let owner = Arc::downgrade(&agent.0);
    let embedder = agent.clone();
    assert!(!agent.requested());
    embedder.request();
    assert!(agent.requested());
    agent.clear();
    assert!(!embedder.requested());
    let bit = embedder.into_atomic();
    bit.store(true, Ordering::Relaxed);
    assert!(agent.requested());
    agent.clear();
    assert!(!bit.load(Ordering::Relaxed));
    drop(bit);
    drop(agent);
    assert!(owner.upgrade().is_none());
}

#[test]
fn native_stack_reserve_uses_thread_bounds() {
    let heap = heap();
    assert!(heap.has_stack_space(4096));
    assert!(!heap.has_stack_space(usize::MAX));
}

#[test]
fn bases_reentry_and_pinned_trace() {
    let heap = heap();
    let child = heap.alloc(Object::new(Value::null()));
    let gc = heap.alloc(Grandchild::new(Child::new(Object::new(Value::bool(true)), 12), Some(child)));
    let base = gc.upcast().upcast();
    let lease = base.borrow().unwrap();
    let value = Value::from(base);
    assert!(value.downcast::<Grandchild>().is_some());
    assert!(value.downcast::<Child>().is_some());
    assert!(value.downcast::<u32>().is_none());
    assert_eq!(lease.x.get().as_bool(), Some(true));
    let callback = || {
        let nested = gc.borrow().unwrap();
        nested.base.base.x.set(heap.alloc(7u8).into());
        heap.collect_with(&(), false);
    };
    callback();
    assert_eq!(*lease.x.get().downcast::<u8>().unwrap().borrow().unwrap(), 7);
    assert!(child.borrow().is_some());
    drop(lease);
    heap.collect_with(&(), false);
    assert!(base.borrow().is_none());
    assert!(child.borrow().is_none());
}

#[test]
fn stale_handle_does_not_cross_types() {
    let heap = heap();
    let sibling = heap.alloc(3u64).borrow().unwrap();
    let first = heap.alloc(1u64);
    let stale = Value::from(first);
    heap.collect_with(&(), false);
    let second = heap.alloc(2i64);
    assert_eq!(*sibling, 3);
    assert_eq!(first.address, second.address);
    assert!(first.borrow().is_none());
    assert!(stale.downcast::<u64>().is_none());
    assert_eq!(*second.borrow().unwrap(), 2);
}

#[test]
fn caller_frame_and_context_drop() {
    #[inline(never)]
    fn create(out: &mut Option<Gc<u32>>) -> Heap {
        let heap = heap();
        *black_box(out) = Some(heap.alloc(123));
        heap
    }
    let mut outer = None;
    let heap = create(&mut outer);
    heap.collect();
    drop(heap);
    assert_eq!(*black_box(outer).unwrap().borrow().unwrap(), 123);
}

#[test]
fn lease_survives_heap_tls_destructor() {
    struct Last(OnceCell<(Gc<u32>, Lease<u32>)>);
    impl Drop for Last {
        fn drop(&mut self) {
            let (gc, lease) = self.0.get().unwrap();
            assert!(gc.borrow().is_none());
            assert_eq!(**lease, 31);
        }
    }
    thread_local! { static LAST: Last = const { Last(OnceCell::new()) }; }
    LAST.with(|slot| {
        let heap = heap();
        let gc = heap.alloc(31u32);
        assert!(slot.0.set((gc, gc.borrow().unwrap())).is_ok());
    });
}

#[test]
fn one_past_end_on_stack() {
    let heap = heap();
    let end = black_box(heap.alloc([17u64; 8]).address + 64);
    heap.collect();
    let gc = Gc::<[u64; 8]>::new(black_box(end) - 64);
    assert_eq!(gc.borrow().unwrap()[7], 17);
    heap.collect_with(&(), false);
    assert!(gc.borrow().is_none());
}

#[test]
fn local_list_survives_growth_and_sweep() {
    let heap = heap();
    let list = heap.list();
    for i in 0..40u32 {
        list.push(&heap, heap.alloc(i).into()).unwrap();
    }
    heap.collect();
    assert_eq!(list.len(), 40);
    for i in 0..40 {
        let gc = list.get(i).unwrap().downcast::<u32>().unwrap();
        assert_eq!(*gc.borrow().unwrap(), i as u32);
    }
    assert!(!list.set(40, Value::null()));
    list.truncate(2);
    assert!(list.get(2).is_none());
    heap.collect_with(&(), false);
    assert!(list.is_empty());
}

#[test]
fn flat_borrow_during_allocation() {
    let heap = heap();
    let flat = heap.flat(&[0u16, 0xd800, 0xffff]).unwrap();
    flat.with(|chars| {
        heap.collect_with(&(), false);
        let _ = heap.alloc(1u16);
        assert_eq!(chars, [0, 0xd800, 0xffff]);
    }).unwrap();
    let empty = heap.flat::<u16>(&[]).unwrap();
    assert_eq!(empty.with(<[u16]>::len), Some(0));
    let large = heap.flat(&[3u8; 70000]).unwrap();
    assert_eq!(large.with(|s| s[69999]), Some(3));
}

#[test]
fn exact_roots_and_frame_reuse() {
    let heap = heap();
    let regs = heap.registers();
    assert_eq!(regs.push_frame(2), Some(0));
    let a = heap.alloc(10u32);
    assert!(regs.set(1, a.into()));
    let b = heap.alloc(20u32);
    heap.set_embedder(b.into());
    let c = heap.alloc(30u32);
    heap.jobs().push(&heap, c.into()).unwrap();
    heap.collect_with(&(), false);
    for gc in [a, b, c] { assert!(gc.borrow().is_some()); }
    regs.truncate(0);
    assert_eq!(regs.push_frame(2), Some(0));
    assert!(regs.get(1).same_bits(Value::undefined()));
    assert!(regs.push_frame(usize::MAX).is_none());
    heap.set_embedder(Value::undefined());
    heap.jobs().truncate(0);
    heap.collect_with(&(), false);
    for gc in [a, b, c] { assert!(gc.borrow().is_none()); }
}

#[test]
fn packed_local_needs_a_lease() {
    #[repr(C, packed)]
    struct Packed { pad: u8, object: Gc<u32> }
    #[repr(align(8))]
    struct Root(Packed);

    #[inline(never)]
    fn create(heap: &Heap, root: &mut Root) -> Lease<u32> {
        let object = heap.alloc(7u32);
        root.0.object = object;
        object.borrow().unwrap()
    }

    #[inline(never)]
    fn collect(heap: &Heap) {
        black_box([0usize; 8192]);
        heap.collect();
    }

    let heap = Heap::new(1024, false);
    let mut root = Root(Packed { pad: 0, object: heap.alloc(5) });
    let lease = create(&heap, black_box(&mut root));
    collect(&heap);
    heap.collect_with(&(), false);
    let object = black_box(root).0.object;
    assert_eq!(*object.borrow().unwrap(), 7);
    drop(lease);
    heap.collect_with(&(), false);
    assert!(object.borrow().is_none());
}

#[test]
fn repeated_weak_reads_keep_one_target_until_job_end() {
    let heap = Heap::new(1024, false);
    let target = heap.alloc(8u32);
    let weak = heap.weak(target);
    heap.end_job();
    let used = heap.used();
    for _ in 0..100_000 { black_box(weak.get(&heap).unwrap()); }
    assert_eq!(heap.used(), used);
    assert!(!heap.limit_pending());
    assert!(collector::lookup::<u32>(target.address).unwrap().kept.get());
    heap.collect_with(&weak, false);
    assert!(target.borrow().is_some());
    heap.end_job();
    assert!(!collector::lookup::<u32>(target.address).unwrap().kept.get());
    heap.collect_with(&weak, false);
    assert!(weak.get(&heap).is_none());
}

#[test]
fn weak_until_end_job() {
    let heap = heap();
    let target = heap.alloc(8u64);
    let weak = heap.weak(target);
    heap.collect_with(&weak, false);
    heap.end_job();
    assert!(weak.get(&heap).is_some());
    heap.collect_with(&weak, false);
    assert!(target.borrow().is_some());
    heap.end_job();
    heap.collect_with(&weak, false);
    assert!(weak.get(&heap).is_none());
    assert!(target.borrow().is_none());
}

#[test]
fn ephemeron_fixed_point_and_dead_cycle() {
    let heap = heap();
    let table = heap.weak_table::<Object, Gc<Object>>();
    let a = heap.alloc(Object::new(Value::undefined()));
    let b = heap.alloc(Object::new(Value::undefined()));
    let c = heap.alloc(Object::new(a.into()));
    table.insert(&heap, b, c).unwrap();
    table.insert(&heap, a, b).unwrap();
    heap.set_embedder(a.into());
    heap.collect_with(&table, false);
    assert!(table.get(a).unwrap().borrow().is_some());
    assert!(table.get(b).unwrap().borrow().is_some());
    heap.set_embedder(Value::undefined());
    heap.collect_with(&table, false);
    assert!(table.get(a).is_none());
    assert!(table.get(b).is_none());
    for gc in [a, b, c] { assert!(gc.borrow().is_none()); }
}

#[test]
fn impossible_byte_length_stops_before_allocation() {
    let heap = Heap::new(usize::MAX, false);
    assert!(heap.bytes(isize::MAX as usize + 1).is_err());
    assert!(heap.take_limit());
    assert_eq!(heap.used(), 0);
}

#[test]
fn bytes_limits_and_cleanup() {
    let heap = Heap::new(128, false);
    let bytes = heap.bytes(64).unwrap().borrow().unwrap();
    assert!(heap.allocated() > 128);
    assert!(heap.used() <= 128);
    assert!(!heap.limit_pending());
    assert!(bytes.write(60, &[1, 2, 3, 4]));
    assert!(!bytes.write(usize::MAX, &[0]));
    let mut out = [0; 4];
    assert!(bytes.read(60, &mut out));
    assert_eq!(out, [1, 2, 3, 4]);
    assert!(!bytes.read(61, &mut out));
    assert!(heap.bytes(64).is_err());
    assert!(heap.limit_pending());
    assert!(heap.take_limit());
    assert!(!heap.limit_pending());
    assert!(heap.bytes(usize::MAX).is_err());
    drop(bytes);
    heap.collect_with(&(), false);
    assert_eq!(heap.used(), 0);
    assert!(heap.try_alloc([0u8; 129]).is_err());
    heap.take_limit();
    let _ = heap.alloc([0u8; 129]);
    assert!(heap.limit_pending());
}

#[test]
fn shared_field_holds_a_counted_copy() {
    cell! { struct Source { bytes: Shared<Buf<u8>> } }
    let heap = heap();
    let mut data = Buf::new();
    data.push(12u8);
    let source = heap.alloc(Source::new(Shared::new(data)));
    let copy = source.borrow().unwrap().bytes.get().get();
    heap.collect_with(&(), false);
    assert_eq!(copy.as_slice(), [12]);
    assert_eq!(Rc::strong_count(&copy), 1);
}

fn backing_storage(stress: bool) {
    const BLOCK: usize = 64 * 1024;
    const HALF: usize = BLOCK / 2;
    let heap = Heap::new(8 * BLOCK, stress);
    assert_eq!((heap.used(), heap.allocated()), (0, 0));

    let first = heap.alloc([0u8; HALF]).borrow().unwrap();
    assert_eq!((heap.used(), heap.allocated()), (HALF, BLOCK));
    let second = heap.alloc([0u8; HALF]).borrow().unwrap();
    assert_eq!((heap.used(), heap.allocated()), (BLOCK, BLOCK));
    let third = heap.alloc([0u8; HALF]).borrow().unwrap();
    assert_eq!((heap.used(), heap.allocated()), (BLOCK + HALF, 2 * BLOCK));

    // The older block now has only its second slot occupied. Its first
    // slot stays available for reuse until the last survivor is gone.
    drop(first);
    heap.collect_with(&(), false);
    assert_eq!((heap.used(), heap.allocated()), (BLOCK, 2 * BLOCK));
    let reused = heap.alloc([0u8; HALF]).borrow().unwrap();
    let fourth = heap.alloc([0u8; HALF]).borrow().unwrap();
    assert_eq!((heap.used(), heap.allocated()), (2 * BLOCK, 2 * BLOCK));
    drop((second, reused));
    heap.collect_with(&(), false);
    assert_eq!((heap.used(), heap.allocated()), (BLOCK, BLOCK));

    let large = heap.alloc([0u8; HALF + 1]).borrow().unwrap();
    assert_eq!(heap.allocated(), BLOCK + HALF + 1);
    drop((third, fourth, large));
    // Reading the counters must not trigger collection.
    assert_eq!(heap.allocated(), BLOCK + HALF + 1);
    heap.collect_with(&(), false);
    assert_eq!((heap.used(), heap.allocated()), (0, 0));

    let a = heap.bytes(12).unwrap().borrow().unwrap();
    let b = heap.bytes(90000).unwrap().borrow().unwrap();
    assert_eq!(heap.used(), 2 * size_of::<Bytes>() + 90012);
    assert_eq!(heap.allocated(), BLOCK + 90012);
    drop(b);
    heap.collect_with(&(), false);
    assert_eq!(heap.allocated(), BLOCK + 12);
    drop(a);
    heap.collect_with(&(), false);
    assert_eq!(heap.allocated(), 0);
}

#[test]
fn allocated_counts_shared_sparse_and_dedicated_blocks() {
    backing_storage(false);
}

#[test]
fn allocated_under_stress_collection() {
    backing_storage(true);
}
