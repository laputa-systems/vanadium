//! Partial port of V8 src/interpreter/interpreter-generator.cc: ordinary and accessor properties.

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
