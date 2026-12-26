//! Partial port of V8 src/builtins/builtins-object-gen.cc: ownership checks without optimized paths.

use js_runtime::{
    Args, Array, Constructor, Context, Date, Entry, Function, Gc, JsError, JsResult, JsString,
    JsSymbol, Key, Limit, Object, PrimitiveWrapper, RegExp, Symbol, Value, accessor, constructor,
    method, unsupported_method,
};

const OBJECT_STATICS: &[Entry] = &[
    unsupported_method("assign", 2, "Object.assign"),
    method("getOwnPropertyDescriptor", 2, descriptor),
    unsupported_method("getOwnPropertyDescriptors", 1, "Object.getOwnPropertyDescriptors"),
    method("getOwnPropertyNames", 1, |cx, args| keys(cx, args, false, false)),
    method("getOwnPropertySymbols", 1, |cx, args| keys(cx, args, true, false)),
    method("hasOwn", 2, has_own),
    method("is", 2, |cx, args| Ok(Value::bool(cx.same_value(args.get(0), args.get(1))))),
    unsupported_method("preventExtensions", 1, "Object.preventExtensions"),
    unsupported_method("seal", 1, "Object.seal"),
    method("create", 2, create),
    unsupported_method("defineProperties", 2, "Object.defineProperties"),
    method("defineProperty", 3, define),
    unsupported_method("freeze", 1, "Object.freeze"),
    method("getPrototypeOf", 1, |cx, args| cx.prototype(cx.to_object(args.get(0))?)),
    unsupported_method("setPrototypeOf", 2, "Object.setPrototypeOf"),
    method("isExtensible", 1, |cx, args| Ok(Value::bool(args.get(0).downcast::<Object>().is_some() && cx.is_extensible(args.get(0))?))),
    unsupported_method("isFrozen", 1, "Object.isFrozen"),
    unsupported_method("isSealed", 1, "Object.isSealed"),
    method("keys", 1, |cx, args| keys(cx, args, false, true)),
    unsupported_method("entries", 1, "Object.entries"),
    unsupported_method("fromEntries", 1, "Object.fromEntries"),
    unsupported_method("values", 1, "Object.values"),
    unsupported_method("groupBy", 2, "Object.groupBy"),
];

const OBJECT_PROTOTYPE: &[Entry] = &[
    unsupported_method("__defineGetter__", 2, "Object.prototype.__defineGetter__"),
    unsupported_method("__defineSetter__", 2, "Object.prototype.__defineSetter__"),
    method("hasOwnProperty", 1, has_own_property),
    unsupported_method("__lookupGetter__", 1, "Object.prototype.__lookupGetter__"),
    unsupported_method("__lookupSetter__", 1, "Object.prototype.__lookupSetter__"),
    unsupported_method("isPrototypeOf", 1, "Object.prototype.isPrototypeOf"),
    method("propertyIsEnumerable", 1, enumerable),
    method("toString", 0, to_string),
    method("valueOf", 0, |cx, args| cx.to_object(args.this())),
    accessor("__proto__", Some(|cx, _| Err(cx.unsupported("Object.prototype.__proto__"))), Some(|cx, _| Err(cx.unsupported("Object.prototype.__proto__")))),
    unsupported_method("toLocaleString", 0, "Object.prototype.toLocaleString"),
];

pub const OBJECT: Constructor = constructor("Object", 1, construct,
    OBJECT_STATICS, OBJECT_PROTOTYPE);

fn construct(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let value = args.get(0);
    if !args.new_target().same_bits(Value::undefined()) && !args.new_target().same_bits(args.callee()) {
        return Err(cx.unsupported("Object subclass"));
    }
    if value.same_bits(Value::undefined()) || value.same_bits(Value::null()) { cx.object() } else { cx.to_object(value) }
}

fn create(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let object = cx.object_with_prototype(args.get(0))?;
    if !args.get(1).same_bits(Value::undefined()) { return Err(cx.unsupported("Object.create descriptors")); }
    Ok(object)
}

fn define(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let object = args.get(0);
    if object.downcast::<Object>().is_none() { return Err(cx.type_error("Object.defineProperty called on non-object")); }
    let key = cx.to_property_key(args.get(1))?;
    let descriptor = cx.to_property_descriptor(args.get(2))?;
    if !cx.define_property(object, key, descriptor)? { return Err(cx.type_error("Cannot redefine property")); }
    Ok(object)
}

fn descriptor(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let object = cx.to_object(args.get(0))?;
    match cx.own_property(object, cx.to_property_key(args.get(1))?)? {
        Some(d) => cx.from_property_descriptor(d),
        None => Ok(Value::undefined()),
    }
}

fn keys(cx: &Context, args: Args<'_>, symbols: bool, enumerable: bool) -> JsResult<Value> {
    let object = cx.to_object(args.get(0))?;
    let keys = cx.own_keys(object)?;
    let result = cx.array()?;
    let mut count = 0;
    for i in 0..keys.len() {
        cx.poll()?;
        let key = keys.get(i).ok_or(Limit)?;
        let value = cx.key_value(key)?;
        if symbols != value.downcast::<JsSymbol>().is_some() { continue; }
        if enumerable && cx.own_property(object, key)?.and_then(|d| d.enumerable) != Some(true) { continue; }
        cx.define(result, Key::index(count).ok_or(Limit)?, value)?;
        count += 1;
    }
    Ok(result)
}

fn has_own(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let object = cx.to_object(args.get(0))?;
    let key = cx.to_property_key(args.get(1))?;
    Ok(Value::bool(cx.own_property(object, key)?.is_some()))
}

fn has_own_property(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let key = cx.to_property_key(args.get(0))?;
    let object = cx.to_object(args.this())?;
    Ok(Value::bool(cx.own_property(object, key)?.is_some()))
}

fn enumerable(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let name = cx.to_property_key(args.get(0))?;
    let property = cx.own_property(cx.to_object(args.this())?, name)?;
    Ok(Value::bool(property.and_then(|d| d.enumerable) == Some(true)))
}

fn to_string(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let value = args.this();
    if value.same_bits(Value::undefined()) { return cx.string("[object Undefined]"); }
    if value.same_bits(Value::null()) { return cx.string("[object Null]"); }
    let object = cx.to_object(value)?;
    let tag = cx.get(object, cx.well_known(Symbol::ToStringTag)?)?;
    if tag.downcast::<JsString>().is_some() { return cx.concat(cx.concat(cx.string("[object ")?, tag)?, cx.string("]")?); }
    let tag = if object.downcast::<Array>().is_some() { "Array" }
        else if cx.is_arguments(object) { "Arguments" }
        else if object.downcast::<Function>().is_some() { "Function" }
        else if object.downcast::<JsError>().is_some() { "Error" }
        else if object.downcast::<Date>().is_some() { "Date" }
        else if object.downcast::<RegExp>().is_some() { "RegExp" }
        else if let Some(wrapper) = object.downcast::<PrimitiveWrapper>().and_then(Gc::borrow) {
            let inner = wrapper.value.get();
            if inner.as_bool().is_some() { "Boolean" }
            else if inner.as_number().is_some() { "Number" }
            else if inner.downcast::<JsString>().is_some() { "String" } else { "Object" }
        } else { "Object" };
    cx.string(&format!("[object {tag}]"))
}
