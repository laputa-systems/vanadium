//! Partial port of V8 src/interpreter/interpreter-generator.cc: missing generators, classes and async execution.
//! Partial port of V8 src/objects/objects.cc: primitive conversions, addition, equality, function names and array definitions.

use js_parser::Method;
use js_runtime::{Attributes, Context, Descriptor, Gc, JsResult, JsSymbol, Value};

fn function_name(cx: &Context, key: Value, method: Method) -> JsResult<Value> {
    let name = if let Some(symbol) = key.downcast::<JsSymbol>().and_then(Gc::borrow) {
        let description = symbol.description.get();
        if description.same_bits(Value::undefined()) { cx.string("")? }
        else { cx.concat(cx.concat(cx.string("[")?, description)?, cx.string("]")?)? }
    } else { key };
    match method {
        Method::Ordinary => Ok(name),
        Method::Get => cx.concat(cx.string("get ")?, name),
        Method::Set => cx.concat(cx.string("set ")?, name),
    }
}

pub(super) fn define(cx: &Context, object: Value, name: Value, value: Value, method: Option<Method>) -> JsResult<()> {
    let key = cx.to_property_key(name)?;
    let Some(method) = method else { return cx.define(object, key, value); };
    let inferred = function_name(cx, name, method)?;
    cx.define_property(value, cx.key("name")?, Descriptor::data(inferred, Attributes::TAG))?;
    if method == Method::Ordinary { return cx.define(object, key, value); }
    let descriptor = Descriptor {
        get: (method == Method::Get).then_some(value),
        set: (method == Method::Set).then_some(value),
        enumerable: Some(true), configurable: Some(true),
        ..Descriptor::default()
    };
    if !cx.define_property(object, key, descriptor)? { return Err(cx.type_error("Cannot redefine property")); }
    Ok(())
}

pub(super) fn copy_properties(cx: &Context, target: Value, value: Value) -> JsResult<()> {
    if value.same_bits(Value::null()) || value.same_bits(Value::undefined()) { return Ok(()); }
    let source = cx.to_object(value)?;
    let keys = cx.own_keys(source)?;
    for i in 0..keys.len() {
        cx.poll()?;
        let key = keys.get(i).ok_or(js_runtime::Limit)?;
        if cx.own_property(source, key)?.and_then(|d| d.enumerable) == Some(true) {
            cx.define(target, key, cx.get(source, key)?)?;
        }
    }
    Ok(())
}

pub(super) fn delete_binding(cx: &Context, binding: Option<Value>, key: js_runtime::Key) -> JsResult<Value> {
    Ok(Value::bool(match binding {
        Some(object) if object.same_bits(cx.global()) => super::globals::current(cx)?.delete(cx, key)?,
        Some(_) => false,
        None => true,
    }))
}
