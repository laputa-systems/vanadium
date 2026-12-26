use js_runtime::{Context, JsResult};

pub(super) fn execute(cx: &Context) -> JsResult<()> {
    Err(cx.unsupported("explicit resource management"))
}
