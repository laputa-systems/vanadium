use js_engine::{Args, ArrayBuffer, Context, Function, Gc, Goal, JsResult, Throw, Value, method};

pub(super) fn initialize(cx: &Context) -> JsResult<Value> {
    js_engine::initialize(cx)?;
    let host = cx.object()?;
    cx.install(host, &[
        method("createRealm", 0, |cx, _| cx.in_realm(cx.new_realm()?, || initialize(cx))),
        method("gc", 0, |cx, _| { cx.heap().collect(); Ok(Value::undefined()) }),
        method("evalScript", 1, evaluate),
        method("detachArrayBuffer", 1, detach),
        method("IsHTMLDDA", 0, |_, _| Ok(Value::null())),
    ])?;
    let html = cx.get(host, cx.key("IsHTMLDDA")?)?;
    html.downcast::<Function>().and_then(Gc::borrow)
        .expect("the freshly installed IsHTMLDDA method is a function")
        .details.get().borrow().expect("live functions trace their details").undetectable.set(true);
    cx.define(host, cx.key("global")?, cx.global())?;
    cx.define(cx.global(), cx.key("$262")?, host)?;
    Ok(host)
}

fn evaluate(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    if !cx.heap().has_stack_space(8 << 20) { return Err(cx.range_error("Maximum call stack size exceeded")); }
    cx.with_str(args.get(0), |source| js_engine::evaluate(cx, source, Goal::Script).map_err(Throw::from))?
}

fn detach(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let buffer = args.get(0).downcast::<ArrayBuffer>().and_then(Gc::borrow)
        .ok_or_else(|| cx.type_error("ArrayBuffer expected"))?;
    buffer.bytes.set(None);
    Ok(Value::undefined())
}
