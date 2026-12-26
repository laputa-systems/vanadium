use js_runtime::{Context, JsResult};

pub(super) fn execute(
    cx: &Context, _: &js_runtime::Lease<super::Frame>, _: js_runtime::Value, _: crate::compile::generators::Opcode,
) -> JsResult<js_runtime::Value> {
    Err(cx.unsupported("generators"))
}

pub(super) fn resume(cx: &Context, args: js_runtime::Args<'_>) -> JsResult<js_runtime::Value> {
    use js_runtime::Intrinsic::{AsyncGeneratorNext, AsyncGeneratorReturn, AsyncGeneratorThrow};
    if [AsyncGeneratorNext, AsyncGeneratorReturn, AsyncGeneratorThrow].iter().any(
        |id| args.callee().same_bits(cx.intrinsic(*id))
    ) {
        return super::r#async::resume(cx, args);
    }
    Err(cx.unsupported("generator resume"))
}

pub(super) fn compile_function(cx: &Context, _: js_runtime::Args<'_>) -> JsResult<js_runtime::Value> {
    Err(cx.unsupported("generators"))
}
