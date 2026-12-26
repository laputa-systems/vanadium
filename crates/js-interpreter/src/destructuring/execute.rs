use js_runtime::{Context, JsResult};

pub(super) fn execute(
    cx: &Context, _: &js_runtime::Lease<super::Frame>, _: js_runtime::Value, _: crate::compile::destructuring::Opcode,
) -> JsResult<js_runtime::Value> {
    Err(cx.unsupported("destructuring"))
}
