//! Window scroll attributes expose the last committed layout offset.

use super::WindowProxy;
use js_engine::{Args, Attributes, Context, Gc, JsResult, Lease, Value, accessor};
use web_paint::Offset;

pub(crate) struct Position(Lease<WindowProxy>);

impl Position {
    pub(crate) fn of(proxy: Value) -> Self {
        Self(proxy.downcast::<WindowProxy>().and_then(Gc::borrow).expect("the page realm traces its window proxy"))
    }

    pub(crate) fn get(&self) -> Offset {
        Offset { x: self.0.scroll_x.get(), y: self.0.scroll_y.get() }
    }

    pub(crate) fn set(&self, offset: Offset) {
        self.0.scroll_x.set(offset.x);
        self.0.scroll_y.set(offset.y);
    }
}

fn receiver(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let value = args.this();
    if value.same_bits(Value::undefined()) || value.same_bits(Value::null()) || value.same_bits(cx.global()) {
        return Ok(cx.global_this());
    }
    if value.downcast::<WindowProxy>().is_none() { return Err(cx.type_error("Illegal invocation")); }
    Ok(value)
}

fn horizontal(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    Ok(Value::number(f64::from(Position::of(receiver(cx, args)?).get().x)))
}

fn vertical(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    Ok(Value::number(f64::from(Position::of(receiver(cx, args)?).get().y)))
}

fn replace(cx: &Context, args: Args<'_>, name: &str) -> JsResult<Value> {
    cx.define(receiver(cx, args)?, cx.key(name)?, args.get(0))?;
    Ok(Value::undefined())
}

pub(super) fn install(cx: &Context) -> JsResult<()> {
    const PROPERTY: Attributes = Attributes { enumerable: true, ..Attributes::TAG };
    cx.install(cx.global(), &[
        accessor("scrollX", Some(horizontal), Some(|cx, a| replace(cx, a, "scrollX"))).attributes(PROPERTY),
        accessor("scrollY", Some(vertical), Some(|cx, a| replace(cx, a, "scrollY"))).attributes(PROPERTY),
        accessor("pageXOffset", Some(horizontal), Some(|cx, a| replace(cx, a, "pageXOffset"))).attributes(PROPERTY),
        accessor("pageYOffset", Some(vertical), Some(|cx, a| replace(cx, a, "pageYOffset"))).attributes(PROPERTY),
    ])
}
