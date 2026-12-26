//! Intrinsic tables for function.

use js_runtime::{
    Args, Attributes, BoundFunction, Constructor, Context, Descriptor, Entry, EntryKey,
    EntryValue, Function, Gc, Intrinsic, JsResult, JsString, Key, Limit, List, Object, Symbol,
    Value, accessor, constant, constructor, method,
};

const FUNCTION_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text(""), Attributes::TAG),
    method("apply", 2, apply),
    method("bind", 1, bind),
    method("call", 1, call),
    method("toString", 0, to_string),
    accessor("arguments", Some(|cx, _| Err(cx.unsupported("Function.prototype.arguments"))), Some(|cx, _| Err(cx.unsupported("Function.prototype.arguments")))),
    accessor("caller", Some(|cx, _| Err(cx.unsupported("Function.prototype.caller"))), Some(|cx, _| Err(cx.unsupported("Function.prototype.caller")))),
    method("", 1, |cx, args| Ok(Value::bool(cx.ordinary_has_instance(args.this(), args.get(0))?))).symbol(Symbol::HasInstance).attributes(Attributes::CONSTANT),
];

pub const FUNCTION: Constructor = constructor("Function", 1, |cx, args| (cx.hooks().compile_function)(cx, args),
    &[], FUNCTION_PROTOTYPE);

pub const GLOBALS: &[Entry] = &[
    method("eval", 1, |cx, args| (cx.hooks().eval)(cx, args)),
];

fn tail(cx: &Context, args: Args<'_>) -> JsResult<List> {
    let list = cx.list();
    for i in 1..args.count() {
        cx.poll()?;
        list.push(cx.heap(), args.get(i))?;
    }
    Ok(list)
}

fn call(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    cx.call_list(args.this(), args.get(0), tail(cx, args)?)
}

fn apply(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    if !cx.is_callable(args.this()) { return Err(cx.type_error("not a function")); }
    let source = args.get(1);
    let list = cx.list();
    if !source.same_bits(Value::null()) && !source.same_bits(Value::undefined()) {
        if source.downcast::<Object>().is_none() { return Err(cx.type_error("CreateListFromArrayLike called on non-object")); }
        let len = cx.to_length(cx.get(source, cx.key("length")?)?)?;
        for i in 0..len {
            cx.poll()?;
            let key = Key::index(i as u32).ok_or_else(|| cx.range_error("Maximum call stack size exceeded"))?;
            list.push(cx.heap(), cx.get(source, key)?)?;
        }
    }
    cx.call_list(args.this(), args.get(0), list)
}

fn bind(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let target = args.this();
    if !cx.is_callable(target) { return Err(cx.type_error("Bind must be called on a function")); }
    let proto = cx.prototype(target)?;
    let bound = cx.heap().try_alloc(BoundFunction::new(cx.object_base(proto, None)?, target, args.get(0), tail(cx, args)?))?;
    let result = cx.native_function(invoke_bound, &[bound.into()])?;
    cx.set_prototype(result, proto)?;
    let f = result.downcast::<Function>().and_then(Gc::borrow).ok_or(Limit)?;
    f.constructible.set(cx.is_constructor(target));
    f.data.set(bound.into());
    let key = cx.key("length")?;
    let mut length = 0.;
    if cx.own_property(target, key)?.is_some() && let Some(n) = cx.get(target, key)?.as_number() {
        length = (js_numbers::to_integer_or_infinity(n) - args.count().saturating_sub(1) as f64).max(0.);
    }
    cx.define_property(result, key, Descriptor::data(Value::number(length), Attributes::TAG))?;
    let key = cx.key("name")?;
    let name = cx.get(target, key)?;
    let mut label = cx.string("bound ")?;
    if name.downcast::<JsString>().is_some() { label = cx.concat(label, name)?; }
    cx.define_property(result, key, Descriptor::data(label, Attributes::TAG))?;
    Ok(result)
}

fn invoke_bound(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let bound = args.captured(0).downcast::<BoundFunction>().and_then(Gc::borrow).ok_or(Limit)?;
    let target = bound.target.get();
    let values = cx.list();
    let prefix = bound.arguments.get();
    for i in 0..prefix.len() {
        cx.poll()?;
        values.push(cx.heap(), prefix.get(i).ok_or(Limit)?)?;
    }
    for i in 0..args.count() {
        cx.poll()?;
        values.push(cx.heap(), args.get(i))?;
    }
    let new_target = args.new_target();
    if new_target.same_bits(Value::undefined()) { cx.call_list(target, bound.receiver.get(), values) }
    else { cx.construct_list(target, values, if new_target.same_bits(args.callee()) { target } else { new_target }) }
}

fn to_string(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let function = args.this().downcast::<Function>().and_then(Gc::borrow)
        .ok_or_else(|| cx.type_error("Function.prototype.toString requires that 'this' be a Function"))?;
    let details = function.details.get().borrow().ok_or(Limit)?;
    if function.native.get().is_none() {
        let range = details.start.get() as usize..details.end.get() as usize;
        return cx.with_str(details.source.get(), |text| cx.utf16(text.get(range).ok_or(Limit)?))?;
    }
    let name = if function.data.get().downcast::<BoundFunction>().is_some() { cx.string("")? }
        else { cx.get(args.this(), cx.key("name")?)? };
    cx.concat(cx.concat(cx.string("function ")?, name)?, cx.string("() { [native code] }")?)
}

fn compile(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    (cx.hooks().compile_function)(cx, args)
}

fn resume(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    (cx.hooks().resume)(cx, args)
}

pub const GENERATOR_FUNCTION: Constructor = constructor("GeneratorFunction", 1, compile, &[], &[
    Entry::new(EntryKey::Name("prototype"), EntryValue::Intrinsic(Intrinsic::GeneratorPrototype), Attributes::TAG),
    Entry::new(EntryKey::Name("constructor"), EntryValue::Intrinsic(Intrinsic::GeneratorFunction), Attributes::TAG),
    constant(Symbol::ToStringTag, "GeneratorFunction"),
]).parent(Intrinsic::Function);

pub const ASYNC_FUNCTION: Constructor = constructor("AsyncFunction", 1, compile, &[], &[
    Entry::new(EntryKey::Name("constructor"), EntryValue::Intrinsic(Intrinsic::AsyncFunction), Attributes::TAG),
    constant(Symbol::ToStringTag, "AsyncFunction"),
]).parent(Intrinsic::Function);

pub const ASYNC_GENERATOR_FUNCTION: Constructor = constructor("AsyncGeneratorFunction", 1, compile, &[], &[
    Entry::new(EntryKey::Name("prototype"), EntryValue::Intrinsic(Intrinsic::AsyncGeneratorPrototype), Attributes::TAG),
    Entry::new(EntryKey::Name("constructor"), EntryValue::Intrinsic(Intrinsic::AsyncGeneratorFunction), Attributes::TAG),
    constant(Symbol::ToStringTag, "AsyncGeneratorFunction"),
]).parent(Intrinsic::Function);

pub const GENERATOR: &[Entry] = &[
    Entry::new(EntryKey::Name("constructor"), EntryValue::Intrinsic(Intrinsic::GeneratorFunctionPrototype), Attributes::TAG),
    method("next", 1, resume),
    method("return", 1, resume),
    method("throw", 1, resume),
    constant(Symbol::ToStringTag, "Generator"),
];

pub const ASYNC_GENERATOR: &[Entry] = &[
    Entry::new(EntryKey::Name("constructor"), EntryValue::Intrinsic(Intrinsic::AsyncGeneratorFunctionPrototype), Attributes::TAG),
    method("next", 1, resume),
    method("return", 1, resume),
    method("throw", 1, resume),
    constant(Symbol::ToStringTag, "AsyncGenerator"),
];
