use js_runtime::{Context, JsResult, Value};

/// Evaluate a parsed module in the current realm.
///
/// # Errors
/// Module records and resolution are not implemented yet.
pub fn evaluate_module(cx: &Context, _: &js_parser::Program, _: Value) -> JsResult<Value> {
    Err(cx.unsupported("modules"))
}

pub(super) fn execute(
    cx: &Context, _: &js_runtime::Lease<super::Frame>, _: js_runtime::Value, _: crate::compile::modules::Opcode,
) -> JsResult<js_runtime::Value> {
    Err(cx.unsupported("modules"))
}
