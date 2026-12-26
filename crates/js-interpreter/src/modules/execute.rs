use js_runtime::{Args, Context, JsResult, Lease, Value};
use crate::compile::modules::Opcode;
use super::Frame;

/// Evaluate a parsed module in the current realm.
///
/// # Errors
/// Module records and resolution are not implemented yet.
pub fn evaluate_module(cx: &Context, _: &js_parser::Program, source: Value) -> JsResult<Value> {
    let entry = cx.native_function(cx.hooks().evaluate_module, &[])?;
    cx.call(entry, Value::undefined(), &[source])
}

pub(super) fn execute(cx: &Context, frame: &Lease<Frame>, _: Value, op: Opcode) -> JsResult<Value> {
    match op {
        Opcode::Import { start, count } => {
            let referrer = frame.code.get().borrow().expect("the frame traces its bytecode").source.get();
            let entry = cx.native_function(cx.hooks().import, &[referrer])?;
            let args = cx.list();
            for i in 0..count {
                cx.poll()?;
                args.push(cx.heap(), cx.heap().registers().get(frame.base.get() + start + i))?;
            }
            cx.call_list(entry, Value::undefined(), args)
        }
        Opcode::Meta => Err(cx.unsupported("modules")),
    }
}

pub(super) fn import(cx: &Context, _: Args<'_>) -> JsResult<Value> {
    Err(cx.unsupported("modules"))
}

pub(super) fn evaluate(cx: &Context, _: Args<'_>) -> JsResult<Value> {
    Err(cx.unsupported("modules"))
}
