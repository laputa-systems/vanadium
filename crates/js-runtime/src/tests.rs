use super::*;

fn stress() -> JsResult<Context> { Context::new(4 << 20, true) }

#[test]
fn call_construct_and_throw_across_realms() -> JsResult<()> {
    let cx = stress()?;
    let main = cx.global();
    cx.set_hooks(Hooks {
        call: |cx, args| {
            assert!(args.captured(0).same_bits(cx.global()));
            assert_eq!(args.count(), 1);
            assert!(args.get(usize::MAX).same_bits(Value::undefined()));
            cx.heap().collect();
            cx.add(args.get(0), Value::number(2.))
        },
        construct: |_, args| Ok(args.new_target()),
        ..Hooks::default()
    });
    let f = cx.in_realm(cx.new_realm()?, || cx.script_function(cx.string("f")?, 0, 1, cx.global()))?;
    assert_eq!(cx.call(f, main, &[Value::number(1.)])?.as_number(), Some(3.));
    assert!(cx.global().same_bits(main));
    assert!(cx.construct(f, &[], f)?.same_bits(f));
    let thrower = cx.native_function(|cx, args| Err(cx.throw(args.get(0))), &[])?;
    let exception = cx.call(thrower, main, &[f]).unwrap_err().exception()?;
    assert!(exception.same_bits(f));
    assert_eq!(cx.heap().registers().top(), 0);
    Ok(())
}

#[test]
fn jobs_survive_uncatchable_stops() -> JsResult<()> {
    let cx = stress()?;
    cx.enqueue_job(|cx, _| {
        assert!(cx.unsupported("no method").exception().is_err());
        assert_eq!(cx.take_stop(), None);
        Ok(Value::bool(false))
    }, &[])?;
    let v = cx.string("queued")?;
    cx.enqueue_job(|cx, args| { cx.set_state(args.captured(0)); Ok(Value::undefined()) }, &[v])?;
    let error = cx.run_jobs().unwrap_err();
    assert!(error.exception().is_err());
    assert!(cx.poll().is_err());
    assert!(cx.state().same_bits(Value::undefined()));
    assert_eq!(cx.take_stop(), Some(Stop::Unsupported("no method")));
    cx.heap().collect();
    cx.run_jobs()?;
    assert!(cx.state().same_bits(v));
    cx.termination_flag().request();
    assert!(cx.poll().is_err());
    assert_eq!(cx.take_stop(), Some(Stop::Terminated));
    assert!(cx.heap().bytes(8 << 20).is_err());
    assert!(cx.poll().is_err());
    assert_eq!(cx.take_stop(), Some(Stop::Memory));
    cx.poll()
}

#[test]
fn aborted_scope_keeps_pending_prefix_and_cursor_after_a_partial_checkpoint() -> JsResult<()> {
    let cx = stress()?;
    cx.enqueue_job(|cx, _| Err(cx.throw(Value::number(42.))), &[])?;
    cx.enqueue_job(|cx, args| {
        cx.set_state(args.captured(0));
        Ok(Value::undefined())
    }, &[cx.string("before")?])?;
    let result = cx.with_job_scope(|| {
        cx.enqueue_job(|_, _| panic!("aborted job"), &[])?;
        cx.run_jobs()
    }, || true);
    assert_eq!(result.unwrap_err().exception()?.as_number(), Some(42.));
    assert_eq!(cx.job_head.get(), 1);
    assert_eq!(cx.heap.jobs().len(), 2);
    cx.heap().collect();
    cx.run_jobs()?;
    assert!(cx.with_str(cx.state(), |s| s.iter().copied().eq("before".encode_utf16()))?);
    assert_eq!(cx.job_head.get(), 0);
    Ok(())
}

#[test]
fn aborted_scope_distinguishes_requeued_callback_after_a_full_checkpoint() -> JsResult<()> {
    fn once(cx: &Context, args: Args<'_>) -> JsResult<Value> {
        assert!(cx.state().same_bits(Value::undefined()));
        cx.set_state(args.captured(0));
        Ok(Value::undefined())
    }
    let cx = stress()?;
    let args = [cx.object()?];
    cx.enqueue_job(once, &args)?;
    cx.with_job_scope(|| {
        cx.run_jobs()?;
        cx.heap().collect();
        cx.enqueue_job(once, &args)
    }, || true)?;
    assert!(cx.state().same_bits(args[0]));
    assert!(cx.heap.jobs().is_empty());
    cx.run_jobs()
}

#[test]
fn only_an_outer_job_scope_can_discard_work_and_stops_remain_pending() -> JsResult<()> {
    let cx = stress()?;
    cx.enqueue_job(|cx, _| {
        cx.with_job_scope(|| cx.enqueue_job(|_, _| panic!("aborted job"), &[]),
            || panic!("still running a job"))?;
        cx.termination_flag().request();
        Ok(Value::undefined())
    }, &[])?;
    assert!(cx.with_job_scope(|| cx.run_jobs(), || true).is_err());
    assert_eq!(cx.take_stop(), Some(Stop::Terminated));
    assert_eq!(cx.job_head.get(), 0);
    assert!(cx.heap.jobs().is_empty());
    cx.enqueue_job(|cx, _| { cx.set_state(Value::bool(true)); Ok(Value::undefined()) }, &[])?;
    cx.run_jobs()?;
    assert_eq!(cx.state().as_bool(), Some(true));
    Ok(())
}

#[test]
fn descriptor_invariants_and_reentrant_receiver() -> JsResult<()> {
    let cx = stress()?;
    let parent = cx.object()?;
    let object = cx.object_with_prototype(parent)?;
    let key = cx.key("x")?;
    let getter = cx.native_function(|cx, args| {
        cx.heap().collect();
        cx.define(args.this(), cx.key("x")?, Value::number(42.))?;
        Ok(args.this())
    }, &[])?;
    assert!(cx.define_property(parent, key, Descriptor { get: Some(getter), ..Descriptor::default() })?);
    assert!(cx.get(object, key)?.same_bits(object));
    assert_eq!(cx.get(object, key)?.as_number(), Some(42.));
    assert!(!cx.delete(parent, key)?);
    assert!(!cx.set_prototype(parent, object)?);
    assert!(!cx.define_property(parent, key, Descriptor::data(Value::null(), Attributes::ORDINARY))?);
    assert!(cx.delete(object, key)?);
    assert!(cx.prevent_extensions(object)?);
    assert!(!cx.define_property(object, key, Descriptor::default())?);
    Ok(())
}

#[test]
fn array_length_and_key_order() -> JsResult<()> {
    let cx = stress()?;
    let a = cx.array()?;
    let sym = cx.well_known(Symbol::Iterator)?;
    cx.define(a, sym, Value::null())?;
    cx.define(a, cx.key("01")?, Value::number(11.))?;
    cx.define(a, cx.key("4294967294")?, Value::number(1.))?;
    assert_eq!(cx.get(a, cx.key("length")?)?.as_number(), Some(u32::MAX as f64));
    assert!(cx.define_property(a, cx.key("2")?, Descriptor::data(Value::null(), Attributes::VARIABLE))?);
    let length = cx.key("length")?;
    assert!(!cx.define_property(a, length, Descriptor::data(Value::number(0.), Attributes::CONSTANT))?);
    assert_eq!(cx.get(a, length)?.as_number(), Some(3.));
    assert!(!cx.has(a, cx.key("4294967294")?)?);
    assert!(!cx.define_property(a, cx.key("3")?, Descriptor::default())?);
    let keys = cx.own_keys(a)?;
    assert_eq!(keys.len(), 4);
    assert_eq!(keys.get(0), Key::index(2));
    assert_eq!(keys.get(1), Some(length));
    assert_eq!(keys.get(2), Some(cx.key("01")?));
    assert_eq!(keys.get(3), Some(sym));
    Ok(())
}

#[test]
fn dictionary_slots_are_private() -> JsResult<()> {
    let cx = Context::new(4 << 20, false)?;
    let a = cx.object()?;
    let b = cx.object()?;
    for i in 0..34 {
        let key = cx.key(&format!("field{i}"))?;
        cx.define(a, key, Value::bool(true))?;
        cx.define(b, key, Value::bool(false))?;
    }
    cx.define(a, cx.key("extra")?, Value::number(12.))?;
    assert!(!cx.has(b, cx.key("extra")?)?);
    cx.delete(a, cx.key("field2")?)?;
    assert_eq!(cx.get(b, cx.key("field2")?)?.as_bool(), Some(false));
    assert_eq!(cx.get(a, cx.key("extra")?)?.as_number(), Some(12.));
    Ok(())
}

#[test]
fn equality_conversion_and_lone_surrogates() -> JsResult<()> {
    let cx = stress()?;
    let nan = Value::number(f64::NAN);
    assert!(!cx.strict_equals(nan, nan));
    assert!(cx.same_value(nan, nan));
    let zero = Value::number(0.);
    let negative = Value::number(-0.);
    assert!(cx.strict_equals(zero, negative));
    assert!(!cx.same_value(zero, negative));
    assert!(cx.same_value_zero(zero, negative));
    let text = cx.utf16(&[0xd800, 0x61])?;
    assert_eq!(cx.to_property_key(text)?, cx.intern(&[0xd800, 0x61])?);
    assert!(cx.strict_equals(cx.get(text, cx.key("0")?)?, cx.utf16(&[0xd800])?));
    let sum = cx.add(cx.bigint(3.into())?, cx.bigint(4.into())?)?;
    assert_eq!(cx.to_number(cx.to_string(sum)?)?, 7.);
    let joined = cx.add(text, Value::number(3.))?;
    cx.with_str(joined, |s| { cx.heap().collect(); assert_eq!(s, &[0xd800, 0x61, 0x33]); })?;
    Ok(())
}

#[test]
fn recursion_throws_range_error_and_unwinds_registers() -> JsResult<()> {
    let cx = Context::new(4 << 20, false)?;
    let f = cx.native_function(|cx, args| cx.call(args.callee(), Value::undefined(), &[]), &[])?;
    let error = cx.call(f, Value::undefined(), &[]).unwrap_err().exception()?;
    assert!(cx.strict_equals(cx.get(error, cx.key("name")?)?, cx.string("RangeError")?));
    assert_eq!(cx.heap().registers().top(), 0);
    cx.poll()
}

#[test]
fn cached_data_tracks_prototype_mutation_and_receiver_writes() -> JsResult<()> {
    let cx = stress()?;
    let function = cx.native_function(|_, args| Ok(args.this()), &[])?.downcast::<Function>().unwrap();
    let proto = cx.object()?;
    let receiver = cx.object_with_prototype(proto)?;
    let key = cx.key("x")?;
    cx.define(proto, key, Value::number(1.))?;
    assert_eq!(cx.get_cached(function, 0, receiver, key)?.as_number(), Some(1.));
    cx.set_cached(function, 1, proto, key, Value::number(2.))?;
    cx.set_cached(function, 1, proto, key, Value::number(3.))?;
    assert_eq!(cx.get_cached(function, 0, receiver, key)?.as_number(), Some(3.));
    cx.set_cached(function, 0, receiver, key, Value::number(4.))?;
    assert_eq!(cx.get_cached(function, 0, receiver, key)?.as_number(), Some(4.));
    assert_eq!(cx.get(proto, key)?.as_number(), Some(3.));
    assert!(cx.delete(receiver, key)?);
    assert!(cx.delete(proto, key)?);
    assert!(cx.get_cached(function, 0, receiver, key)?.same_bits(Value::undefined()));
    Ok(())
}

#[test]
fn declarative_installation_preserves_aliases_and_attributes() -> JsResult<()> {
    fn create(cx: &Context, _: Args<'_>) -> JsResult<Value> { cx.object() }
    const PROTOTYPE: &[Entry] = &[
        method("entries", 0, |_, args| Ok(args.this())),
        alias(Symbol::Iterator, "entries"),
        getter("size", |_, _| Ok(Value::number(12.))),
        constant(Symbol::ToStringTag, "Map"),
        unsupported_method("clear", 0, "Map.prototype.clear"),
    ];
    const MAP: Constructor = constructor("Map", 0, create, &[], PROTOTYPE);
    let cx = stress()?;
    let ctor = cx.install_constructor(MAP, Intrinsic::Map, Intrinsic::MapPrototype)?;
    let proto = cx.intrinsic(Intrinsic::MapPrototype);
    assert!(cx.get(ctor, cx.key("prototype")?)?.same_bits(proto));
    assert!(cx.construct(ctor, &[], ctor)?.downcast::<Object>().is_some());
    assert_eq!(cx.get(proto, cx.key("size")?)?.as_number(), Some(12.));
    let entries = cx.get(proto, cx.key("entries")?)?;
    assert!(entries.same_bits(cx.get(proto, cx.well_known(Symbol::Iterator)?)?));
    let desc = cx.own_property(proto, cx.key("entries")?)?.unwrap();
    assert_eq!(desc.enumerable, Some(false));
    assert_eq!(desc.configurable, Some(true));
    assert_eq!(desc.writable, Some(true));
    let round_trip = cx.to_property_descriptor(cx.from_property_descriptor(desc)?)?;
    assert!(round_trip.value.unwrap().same_bits(entries));
    let unsupported = cx.get(proto, cx.key("clear")?)?;
    assert!(cx.call(unsupported, proto, &[]).unwrap_err().exception().is_err());
    assert_eq!(cx.take_stop(), Some(Stop::Unsupported("Map.prototype.clear")));
    Ok(())
}

#[test]
fn iterator_close_preserves_exception_but_propagates_stop() -> JsResult<()> {
    let cx = stress()?;
    let object = cx.object()?;
    cx.define(object, cx.well_known(Symbol::Iterator)?, cx.native_function(|_, args| Ok(args.this()), &[])?)?;
    let key = cx.key("return")?;
    cx.define(object, key, cx.native_function(|cx, _| Err(cx.throw(Value::number(2.))), &[])?)?;
    let original = || -> JsResult<()> { Err(cx.throw(Value::number(1.))) };
    let error = cx.iterator(object)?.close_on(&cx, original()).unwrap_err();
    assert_eq!(error.exception()?.as_number(), Some(1.));
    let error = cx.iterator(object)?.close_on(&cx, Ok(())).unwrap_err();
    assert_eq!(error.exception()?.as_number(), Some(2.));
    cx.define(object, key, cx.native_function(|cx, _| Err(cx.unsupported("close")), &[])?)?;
    let stop = cx.iterator(object)?.close_on(&cx, original()).unwrap_err();
    assert!(stop.exception().is_err());
    assert_eq!(cx.take_stop(), Some(Stop::Unsupported("close")));
    Ok(())
}

#[test]
fn deferred_method_keeps_private_metadata_and_attributes() -> JsResult<()> {
    let cx = stress()?;
    let target = cx.object()?;
    const TABLE: &[Entry] = &[unsupported_method("pendingMethod", 1, "pending method")];
    assert!(cx.defer(Value::null(), TABLE).unwrap_err().exception().is_ok());
    cx.defer(target, TABLE)?;
    cx.heap().collect();
    let method = cx.get(target, cx.key("pendingMethod")?)?;
    let property = cx.own_property(target, cx.key("pendingMethod")?)?.unwrap();
    assert_eq!(property.writable, Some(true));
    assert_eq!(property.enumerable, Some(false));
    assert_eq!(property.configurable, Some(true));
    cx.define(method, cx.key("name")?, cx.string("replacement")?)?;
    cx.heap().collect();
    assert!(cx.call(method, target, &[Value::null()]).unwrap_err().exception().is_err());
    assert_eq!(cx.take_stop(), Some(Stop::Unsupported("pending method")));
    assert!(!format!("{cx:?}").contains("replacement"));
    Ok(())
}

#[test]
fn private_shapes_and_sparse_elements_survive_collection() -> JsResult<()> {
    let cx = stress()?;
    let array = cx.array()?;
    for i in 0..36 {
        let key = cx.key(&format!("field{i}"))?;
        cx.define(array, key, Value::number(i as f64))?;
    }
    let last = cx.key("field35")?;
    assert!(cx.delete(array, cx.key("field17")?)?);
    cx.define(array, cx.key("9")?, cx.string("nine")?)?;
    cx.define(array, cx.key("2")?, cx.string("two")?)?;
    cx.heap().collect();
    assert_eq!(cx.get(array, last)?.as_number(), Some(35.));
    assert_eq!(cx.get(array, cx.key("length")?)?.as_number(), Some(10.));
    assert!(cx.strict_equals(cx.get(array, cx.key("2")?)?, cx.string("two")?));
    assert!(cx.set_prototype(array, cx.object()?)?);
    cx.set(array, cx.key("length")?, Value::number(4.))?;
    assert!(!cx.has(array, cx.key("9")?)?);
    assert_eq!(cx.own_keys(array)?.len(), 37);
    Ok(())
}
