use js_runtime::{Context, JsResult};

pub(super) fn execute(
    cx: &Context, _: &js_runtime::Lease<super::Frame>, _: js_runtime::Value, _: crate::compile::eval::Opcode,
) -> JsResult<js_runtime::Value> {
    Err(cx.unsupported("with statement"))
}

pub(super) fn direct(cx: &Context, env: js_runtime::Gc<super::Environment>, strict: bool, args: js_runtime::List) -> JsResult<js_runtime::Value> {
    use js_runtime::Value;
    let entry = cx.native_function(cx.hooks().eval, &[env.into(), Value::bool(strict)])?;
    cx.call_list(entry, Value::undefined(), args)
}

pub(super) fn evaluate(cx: &Context, args: js_runtime::Args<'_>) -> JsResult<js_runtime::Value> {
    if args.get(0).downcast::<js_runtime::JsString>().is_none() { return Ok(args.get(0)); }
    cx.check_compilation(js_runtime::Compilation::Eval, args.get(0))?;
    Err(cx.unsupported("eval"))
}
