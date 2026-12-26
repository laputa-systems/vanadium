//! Partial port of V8 src/interpreter/interpreter-generator.cc: missing generators, classes and async execution.

use js_parser::Method;
use js_runtime::{Context, Descriptor, JsResult, Value};

pub(super) fn define(cx: &Context, object: Value, name: Value, value: Value, method: Option<Method>) -> JsResult<()> {
    let key = cx.to_property_key(name)?;
    if !matches!(method, Some(Method::Get | Method::Set)) { return cx.define(object, key, value); }
    let descriptor = Descriptor {
        get: (method == Some(Method::Get)).then_some(value),
        set: (method == Some(Method::Set)).then_some(value),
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
