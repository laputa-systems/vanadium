//! Partial port of V8 src/objects/objects.cc: primitive conversions, addition, equality, function names and array definitions.

use js_runtime::{
    Args, Array, Attributes, Constructor, Context, Entry, EntryKey, EntryValue, Function, Gc, Intrinsic,
    JsResult, Key, Limit, Object, Symbol, Value, cell, constant, constructor, getter, method,
    unsupported_method,
};

const ARRAY_STATICS: &[Entry] = &[
    method("isArray", 1, |_, args| Ok(Value::bool(args.get(0).downcast::<Array>().is_some()))),
    unsupported_method("from", 1, "Array.from"),
    unsupported_method("fromAsync", 1, "Array.fromAsync"),
    unsupported_method("of", 0, "Array.of"),
    getter("", |_, args| Ok(args.this())).symbol(Symbol::Species),
];

const ARRAY_PROTOTYPE: &[Entry] = &[
    unsupported_method("at", 1, "Array.prototype.at"),
    method("concat", 1, concat),
    unsupported_method("copyWithin", 2, "Array.prototype.copyWithin"),
    unsupported_method("fill", 1, "Array.prototype.fill"),
    unsupported_method("find", 1, "Array.prototype.find"),
    unsupported_method("findIndex", 1, "Array.prototype.findIndex"),
    unsupported_method("findLast", 1, "Array.prototype.findLast"),
    unsupported_method("findLastIndex", 1, "Array.prototype.findLastIndex"),
    unsupported_method("lastIndexOf", 1, "Array.prototype.lastIndexOf"),
    unsupported_method("pop", 0, "Array.prototype.pop"),
    method("push", 1, push),
    unsupported_method("reverse", 0, "Array.prototype.reverse"),
    unsupported_method("shift", 0, "Array.prototype.shift"),
    unsupported_method("unshift", 1, "Array.prototype.unshift"),
    method("slice", 2, slice),
    unsupported_method("sort", 1, "Array.prototype.sort"),
    unsupported_method("splice", 2, "Array.prototype.splice"),
    method("includes", 1, |cx, args| search(cx, args, true)),
    method("indexOf", 1, |cx, args| search(cx, args, false)),
    method("join", 1, join),
    unsupported_method("keys", 0, "Array.prototype.keys"),
    unsupported_method("entries", 0, "Array.prototype.entries"),
    method("values", 0, values),
    method("forEach", 1, for_each),
    unsupported_method("filter", 1, "Array.prototype.filter"),
    unsupported_method("flat", 0, "Array.prototype.flat"),
    unsupported_method("flatMap", 1, "Array.prototype.flatMap"),
    method("map", 1, map),
    unsupported_method("every", 1, "Array.prototype.every"),
    unsupported_method("some", 1, "Array.prototype.some"),
    unsupported_method("reduce", 1, "Array.prototype.reduce"),
    unsupported_method("reduceRight", 1, "Array.prototype.reduceRight"),
    unsupported_method("toReversed", 0, "Array.prototype.toReversed"),
    unsupported_method("toSorted", 1, "Array.prototype.toSorted"),
    unsupported_method("toSpliced", 2, "Array.prototype.toSpliced"),
    unsupported_method("with", 2, "Array.prototype.with"),
    unsupported_method("toLocaleString", 0, "Array.prototype.toLocaleString"),
    method("toString", 0, array_to_string),
    Entry::new(EntryKey::Name(""), EntryValue::Alias("values"), Attributes::METHOD).symbol(Symbol::Iterator),
    Entry::new(EntryKey::Name(""), EntryValue::Unscopables(&["at", "copyWithin", "entries", "fill", "find", "findIndex", "findLast", "findLastIndex", "flat", "flatMap", "includes", "keys", "toReversed", "toSorted", "toSpliced", "values"]), Attributes::TAG).symbol(Symbol::Unscopables),
];

pub const ARRAY: Constructor = constructor("Array", 1, construct,
    ARRAY_STATICS, ARRAY_PROTOTYPE);

fn push(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let object = cx.to_object(args.this())?;
    let length = cx.key("length")?;
    let mut size = cx.to_length(cx.get(object, length)?)?;
    if size.saturating_add(args.count()) > 9_007_199_254_740_991 { return Err(cx.type_error("Invalid array length")); }
    for i in 0..args.count() {
        cx.poll()?;
        cx.set(object, cx.key(&size.to_string())?, args.get(i))?;
        size += 1;
    }
    let result = Value::number(size as f64);
    cx.set(object, length, result)?;
    Ok(result)
}

fn join(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let object = cx.to_object(args.this())?;
    let length = cx.to_length(cx.get(object, cx.key("length")?)?)?;
    let separator = if args.get(0).same_bits(Value::undefined()) { cx.string(",")? } else { cx.to_string(args.get(0))? };
    let mut text = cx.string("")?;
    for i in 0..length {
        cx.poll()?;
        if i != 0 { text = cx.concat(text, separator)?; }
        let value = cx.get(object, cx.key(&i.to_string())?)?;
        if !value.same_bits(Value::undefined()) && !value.same_bits(Value::null()) {
            text = cx.concat(text, cx.to_string(value)?)?;
        }
    }
    Ok(text)
}

fn for_each(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let object = cx.to_object(args.this())?;
    let length = cx.to_length(cx.get(object, cx.key("length")?)?)?;
    let callback = args.get(0);
    if !cx.is_callable(callback) { return Err(cx.type_error("not a function")); }
    for i in 0..length {
        cx.poll()?;
        let key = cx.key(&i.to_string())?;
        if cx.has(object, key)? {
            cx.call(callback, args.get(1), &[cx.get(object, key)?, Value::number(i as f64), object])?;
        }
    }
    Ok(Value::undefined())
}

fn construct(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let array = cx.array()?;
    let target = args.new_target();
    if !target.same_bits(Value::undefined()) && !target.same_bits(args.callee()) {
        let proto = cx.get(target, cx.key("prototype")?)?;
        if proto.downcast::<Object>().is_some() { cx.set_prototype(array, proto)?; }
    }
    if args.count() == 1 && args.get(0).as_number().is_some() {
        cx.set(array, cx.key("length")?, args.get(0))?;
    } else {
        for i in 0..args.count() {
            cx.poll()?;
            cx.define(array, Key::index(i as u32).ok_or(Limit)?, args.get(i))?;
        }
    }
    Ok(array)
}

fn species_create(cx: &Context, object: Value, length: usize) -> JsResult<Value> {
    let size = Value::number(length as f64);
    if object.downcast::<Array>().is_some() {
        let mut constructor = cx.get(object, cx.key("constructor")?)?;
        if let Some(function) = constructor.downcast::<Function>().and_then(Gc::borrow)
            && function.constructible.get() {
            let realm = function.realm.get();
            if !Value::from(cx.realm()).same_bits(realm.into())
                && cx.in_realm(realm, || Ok(constructor.same_bits(cx.intrinsic(Intrinsic::Array))))? {
                constructor = Value::undefined();
            }
        }
        if constructor.downcast::<Object>().is_some() {
            constructor = cx.get(constructor, cx.well_known(Symbol::Species)?)?;
            if constructor.same_bits(Value::null()) { constructor = Value::undefined(); }
        }
        if !constructor.same_bits(Value::undefined()) {
            return cx.construct(constructor, &[size], constructor);
        }
    }
    let array = cx.array()?;
    cx.set(array, cx.key("length")?, size)?;
    Ok(array)
}

fn slice(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let object = cx.to_object(args.this())?;
    let length = cx.to_length(cx.get(object, cx.key("length")?)?)?;
    let start = cx.relative_index(args.get(0), length)?;
    let end = if args.get(1).same_bits(Value::undefined()) { length } else { cx.relative_index(args.get(1), length)? };
    let count = end.saturating_sub(start);
    let result = species_create(cx, object, count)?;
    for i in 0..count {
        cx.poll()?;
        let key = cx.key(&(start + i).to_string())?;
        if cx.has(object, key)? {
            cx.define(result, cx.key(&i.to_string())?, cx.get(object, key)?)?;
        }
    }
    cx.set(result, cx.key("length")?, Value::number(count as f64))?;
    Ok(result)
}

fn map(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let object = cx.to_object(args.this())?;
    let length = cx.to_length(cx.get(object, cx.key("length")?)?)?;
    let callback = args.get(0);
    if !cx.is_callable(callback) { return Err(cx.type_error("not a function")); }
    let array = species_create(cx, object, length)?;
    for i in 0..length {
        cx.poll()?;
        let key = cx.key(&i.to_string())?;
        if cx.has(object, key)? {
            let item = cx.call(callback, args.get(1), &[cx.get(object, key)?, Value::number(i as f64), object])?;
            cx.define(array, key, item)?;
        }
    }
    Ok(array)
}

fn concat(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let source = cx.to_object(args.this())?;
    let output = species_create(cx, source, 0)?;
    let mut count = 0usize;
    for i in 0..=args.count() {
        cx.poll()?;
        let value = if i == 0 { source } else { args.get(i - 1) };
        let spread = if value.downcast::<Object>().is_none() { false } else {
            let override_value = cx.get(value, cx.well_known(Symbol::IsConcatSpreadable)?)?;
            if override_value.same_bits(Value::undefined()) { value.downcast::<Array>().is_some() }
            else { cx.to_boolean(override_value) }
        };
        let length = if spread { cx.to_length(cx.get(value, cx.key("length")?)?)? } else { 1 };
        if count.saturating_add(length) > 9_007_199_254_740_991 { return Err(cx.type_error("Invalid array length")); }
        for j in 0..length {
            cx.poll()?;
            let key = cx.key(&j.to_string())?;
            if !spread || cx.has(value, key)? {
                let item = if spread { cx.get(value, key)? } else { value };
                cx.define(output, cx.key(&count.to_string())?, item)?;
            }
            count += 1;
        }
    }
    cx.set(output, cx.key("length")?, Value::number(count as f64))?;
    Ok(output)
}

fn search(cx: &Context, args: Args<'_>, includes: bool) -> JsResult<Value> {
    let object = cx.to_object(args.this())?;
    let length = cx.to_length(cx.get(object, cx.key("length")?)?)?;
    if length > 0 {
        let offset = cx.to_integer_or_infinity(args.get(1))?;
        let start = if offset < 0. { length.saturating_sub((-offset) as usize) } else { offset as usize };
        for i in start..length {
            cx.poll()?;
            let key = cx.key(&i.to_string())?;
            if includes {
                if cx.same_value_zero(args.get(0), cx.get(object, key)?) { return Ok(Value::bool(true)); }
            } else if cx.has(object, key)? && cx.strict_equals(args.get(0), cx.get(object, key)?) {
                return Ok(Value::number(i as f64));
            }
        }
    }
    Ok(if includes { Value::bool(false) } else { Value::number(-1.) })
}

fn array_to_string(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let array = cx.to_object(args.this())?;
    let join = cx.get(array, cx.key("join")?)?;
    if !cx.is_callable(join) { return Err(cx.unsupported("Array.prototype.toString fallback")); }
    cx.call(join, array, &[])
}

cell! { struct ArrayIterator: Object { source: Value, index: usize } }

pub const ITERATOR: &[Entry] = &[
    method("next", 0, next),
    constant(Symbol::ToStringTag, "Array Iterator"),
];

fn values(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let source = cx.to_object(args.this())?;
    let base = cx.object_base(cx.intrinsic(Intrinsic::ArrayIteratorPrototype), None)?;
    Ok(cx.heap().try_alloc(ArrayIterator::new(base, source, 0))?.into())
}

fn next(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let iterator = args.this().downcast::<ArrayIterator>().and_then(Gc::borrow)
        .ok_or_else(|| cx.incompatible("Array Iterator.prototype.next", args.this()))?;
    let source = iterator.source.get();
    let index = iterator.index.get();
    let done = source.same_bits(Value::undefined()) || index >= cx.to_length(cx.get(source, cx.key("length")?)?)?;
    let value = if done {
        iterator.source.set(Value::undefined());
        Value::undefined()
    } else {
        iterator.index.set(index + 1);
        cx.get(source, cx.key(&index.to_string())?)?
    };
    let result = cx.object()?;
    cx.define(result, cx.key("value")?, value)?;
    cx.define(result, cx.key("done")?, Value::bool(done))?;
    Ok(result)
}
