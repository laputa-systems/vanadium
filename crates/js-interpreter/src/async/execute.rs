use js_runtime::{Context, JsResult};

pub(super) fn execute(
    cx: &Context, _: &js_runtime::Lease<super::Frame>, _: js_runtime::Value, _: crate::compile::r#async::Opcode,
) -> JsResult<js_runtime::Value> {
    Err(cx.unsupported("async functions"))
}

pub(super) fn resume(cx: &Context, _: js_runtime::Args<'_>) -> JsResult<js_runtime::Value> {
    Err(cx.unsupported("async generator resume"))
}

pub(super) fn compile_function(cx: &Context, _: js_runtime::Args<'_>) -> JsResult<js_runtime::Value> {
    Err(cx.unsupported("async functions"))
}
