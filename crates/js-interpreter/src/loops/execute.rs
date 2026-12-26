//! Partial port of V8 src/interpreter/interpreter-generator.cc: missing generators, classes and async execution.

use js_runtime::{Context, Gc, JsResult, JsSymbol, Key, Limit, List, Value, cell};

cell! { struct Cursor { object: Value, seen: List<Key>, keys: List<Key>, index: usize } }

pub(super) fn enumerate(cx: &Context, value: Value) -> JsResult<Value> {
    let object = if value.same_bits(Value::undefined()) || value.same_bits(Value::null()) { Value::null() }
        else { cx.to_object(value)? };
    let keys = if object.same_bits(Value::null()) { cx.heap().list_of() } else { cx.own_keys(object)? };
    Ok(cx.heap().try_alloc(Cursor::new(object, cx.heap().list_of(), keys, 0))?.into())
}

pub(super) fn next(cx: &Context, cursor: Value) -> JsResult<Option<Value>> {
    let state = cursor.downcast::<Cursor>().and_then(Gc::borrow).ok_or(Limit)?;
    let seen = state.seen.get();
    while !state.object.get().same_bits(Value::null()) {
        cx.poll()?;
        let object = state.object.get();
        let Some(key) = state.keys.get().get(state.index.get()) else {
            let parent = cx.prototype(object)?;
            state.object.set(parent);
            if !parent.same_bits(Value::null()) {
                state.keys.set(cx.own_keys(parent)?);
                state.index.set(0);
            }
            continue;
        };
        state.index.set(state.index.get() + 1);
        if key.as_name().and_then(Value::downcast::<JsSymbol>).is_some() { continue; }
        if (0..seen.len()).any(|i| seen.get(i) == Some(key)) { continue; }
        if let Some(property) = cx.own_property(object, key)? {
            seen.push(cx.heap(), key)?;
            if property.enumerable == Some(true) { return Ok(Some(cx.key_value(key)?)); }
        }
    }
    Ok(None)
}

pub(super) fn execute(
    cx: &Context, _: &js_runtime::Lease<super::Frame>, _: js_runtime::Value, instruction: crate::compile::loops::Opcode,
) -> JsResult<js_runtime::Value> {
    use crate::compile::loops::Opcode;
    Err(cx.unsupported(match instruction {
        Opcode::ForOf => "for-of",
        Opcode::Label => "labelled statements",
    }))
}
