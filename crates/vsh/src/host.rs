use js_engine::{Args, ArrayBuffer, Context, Function, Gc, Goal, JsResult, Throw, Value, method};

use js_engine::{Compilation, Host, ZoneInterval};

pub(super) struct Shell;

impl Host for Shell {
    fn now(&self, _: &Context) -> JsResult<i128> {
        use std::time::{SystemTime, UNIX_EPOCH};
        Ok(match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(delta) => delta.as_nanos() as i128,
            Err(before) => -(before.duration().as_nanos() as i128),
        })
    }

    fn time_zone(&self, cx: &Context, name: Option<&[u16]>, _: i128) -> JsResult<ZoneInterval> {
        if let Some(name) = name && !name.iter().copied().eq("UTC".encode_utf16())
            && !name.iter().copied().eq("Etc/UTC".encode_utf16()) {
            return Err(cx.unsupported("named time zones"));
        }
        Ok(ZoneInterval { name: cx.string("UTC")?, offset_ns: 0, start_ns: None, end_ns: None })
    }

    fn random_seed(&self, _: &Context) -> JsResult<u64> {
        use std::hash::{BuildHasher, Hasher, RandomState};
        Ok(RandomState::new().build_hasher().finish())
    }

    fn may_compile_strings(&self, _: &Context, _: Compilation, _: Value) -> JsResult<bool> {
        Ok(true)
    }

    fn console(&self, _: &Context, text: &[u16]) -> JsResult<()> {
        println!("{}", String::from_utf16_lossy(text));
        Ok(())
    }
}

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
