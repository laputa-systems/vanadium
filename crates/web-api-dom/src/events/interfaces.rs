use js_engine::{Args, Attributes, Context, Entry, Gc, JsResult, Lease, Symbol, Value,
    accessor, constant, getter, method, unsupported_method};
use super::{Event, MouseEvent, WheelEvent, nodes};
use crate::PROPERTY;

pub(super) fn construct(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    if args.new_target().same_bits(Value::undefined()) {
        return Err(cx.type_error("Constructor requires new"));
    }
    Err(cx.unsupported("script event construction"))
}

fn event(cx: &Context, args: Args<'_>) -> JsResult<Lease<Event>> {
    args.this().downcast::<Event>().and_then(Gc::borrow).ok_or_else(|| cx.type_error("Illegal invocation"))
}

fn mouse(cx: &Context, args: Args<'_>) -> JsResult<Lease<MouseEvent>> {
    args.this().downcast::<MouseEvent>().and_then(Gc::borrow).ok_or_else(|| cx.type_error("Illegal invocation"))
}

fn wheel(cx: &Context, args: Args<'_>) -> JsResult<Lease<WheelEvent>> {
    args.this().downcast::<WheelEvent>().and_then(Gc::borrow).ok_or_else(|| cx.type_error("Illegal invocation"))
}

pub(super) fn trusted(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    event(cx, args)?;
    Ok(Value::bool(true))
}

fn prevent_default(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let event = event(cx, args)?;
    if event.cancelable.get() && !event.passive.get() { event.canceled.set(true); }
    Ok(Value::undefined())
}

const EVENT: &[Entry] = &[
    constant(Symbol::ToStringTag, "Event"),
    getter("type", |cx, a| Ok(event(cx, a)?.name.get())).attributes(PROPERTY),
    getter("target", |cx, a| Ok(event(cx, a)?.target.get())).attributes(PROPERTY),
    getter("currentTarget", |cx, a| Ok(event(cx, a)?.current.get())).attributes(PROPERTY),
    getter("eventPhase", |cx, a| Ok(Value::number(event(cx, a)?.phase.get() as f64))).attributes(PROPERTY),
    getter("bubbles", |cx, a| Ok(Value::bool(event(cx, a)?.bubbles.get()))).attributes(PROPERTY),
    getter("cancelable", |cx, a| Ok(Value::bool(event(cx, a)?.cancelable.get()))).attributes(PROPERTY),
    getter("composed", |cx, a| Ok(Value::bool(event(cx, a)?.composed.get()))).attributes(PROPERTY),
    getter("defaultPrevented", |cx, a| Ok(Value::bool(event(cx, a)?.canceled.get()))).attributes(PROPERTY),
    method("preventDefault", 0, prevent_default).attributes(Attributes::ORDINARY),
    method("stopPropagation", 0, |cx, a| {
        event(cx, a)?.stopped.set(true);
        Ok(Value::undefined())
    }).attributes(Attributes::ORDINARY),
    method("stopImmediatePropagation", 0, |cx, a| {
        let event = event(cx, a)?;
        event.stopped.set(true);
        event.immediate.set(true);
        Ok(Value::undefined())
    }).attributes(Attributes::ORDINARY),
    accessor("cancelBubble", Some(|cx, a| Ok(Value::bool(event(cx, a)?.stopped.get()))), Some(|cx, a| {
        let event = event(cx, a)?;
        if cx.to_boolean(a.get(0)) { event.stopped.set(true); }
        Ok(Value::undefined())
    })).attributes(PROPERTY),
    accessor("returnValue", Some(|cx, a| Ok(Value::bool(!event(cx, a)?.canceled.get()))), Some(|cx, a| {
        if !cx.to_boolean(a.get(0)) { return prevent_default(cx, a); }
        event(cx, a)?;
        Ok(Value::undefined())
    })).attributes(PROPERTY),
    unsupported_method("composedPath", 0, "event composed path").attributes(Attributes::ORDINARY),
];

const UI: &[Entry] = &[
    constant(Symbol::ToStringTag, "UIEvent"),
    getter("view", |cx, a| Ok(mouse(cx, a)?.view.get())).attributes(PROPERTY),
    getter("detail", |cx, a| Ok(Value::number(mouse(cx, a)?.detail.get() as f64))).attributes(PROPERTY),
];

const MOUSE: &[Entry] = &[
    constant(Symbol::ToStringTag, "MouseEvent"),
    getter("clientX", |cx, a| Ok(Value::number(mouse(cx, a)?.client_x.get() as f64))).attributes(PROPERTY),
    getter("clientY", |cx, a| Ok(Value::number(mouse(cx, a)?.client_y.get() as f64))).attributes(PROPERTY),
    getter("pageX", |cx, a| Ok(Value::number(mouse(cx, a)?.page_x.get()))).attributes(PROPERTY),
    getter("pageY", |cx, a| Ok(Value::number(mouse(cx, a)?.page_y.get()))).attributes(PROPERTY),
    getter("button", |cx, a| Ok(Value::number(mouse(cx, a)?.button.get() as f64))).attributes(PROPERTY),
    getter("buttons", |cx, a| Ok(Value::number(mouse(cx, a)?.buttons.get() as f64))).attributes(PROPERTY),
];

fn ticks(delta: f64) -> Value {
    Value::number(if delta == 0. { 0. } else { -120. * delta.signum() })
}

const WHEEL: &[Entry] = &[
    constant(Symbol::ToStringTag, "WheelEvent"),
    getter("deltaX", |cx, a| Ok(Value::number(wheel(cx, a)?.delta_x.get()))).attributes(PROPERTY),
    getter("deltaY", |cx, a| Ok(Value::number(wheel(cx, a)?.delta_y.get()))).attributes(PROPERTY),
    getter("deltaZ", |cx, a| { wheel(cx, a)?; Ok(Value::number(0.)) }).attributes(PROPERTY),
    getter("deltaMode", |cx, a| { wheel(cx, a)?; Ok(Value::number(0.)) }).attributes(PROPERTY),
    getter("wheelDeltaX", |cx, a| Ok(ticks(wheel(cx, a)?.delta_x.get()))).attributes(PROPERTY),
    getter("wheelDeltaY", |cx, a| Ok(ticks(wheel(cx, a)?.delta_y.get()))).attributes(PROPERTY),
    getter("wheelDelta", |cx, a| {
        let event = wheel(cx, a)?;
        let y = event.delta_y.get();
        Ok(ticks(if y == 0. { event.delta_x.get() } else { y }))
    }).attributes(PROPERTY),
];

pub(super) fn install(cx: &Context) -> JsResult<(Value, Value, Value)> {
    let event = nodes::interface(cx, "Event", None, construct)?;
    let ui = nodes::interface(cx, "UIEvent", Some(&event), construct)?;
    let mouse = nodes::interface(cx, "MouseEvent", Some(&ui), construct)?;
    let wheel = nodes::interface(cx, "WheelEvent", Some(&mouse), construct)?;
    for (interface, entries) in [(&event, EVENT), (&ui, UI), (&mouse, MOUSE), (&wheel, WHEEL)] {
        nodes::define(cx, interface.constructor, "length", Value::number(1.), Attributes::TAG)?;
        cx.defer(interface.prototype, entries)?;
    }
    for (i, name) in ["NONE", "CAPTURING_PHASE", "AT_TARGET", "BUBBLING_PHASE"].into_iter().enumerate() {
        for object in [event.constructor, event.prototype] {
            nodes::define(cx, object, name, Value::number(i as f64), Attributes::ENUMERABLE)?;
        }
    }
    for (i, name) in ["DOM_DELTA_PIXEL", "DOM_DELTA_LINE", "DOM_DELTA_PAGE"].into_iter().enumerate() {
        for object in [wheel.constructor, wheel.prototype] {
            nodes::define(cx, object, name, Value::number(i as f64), Attributes::ENUMERABLE)?;
        }
    }
    Ok((event.prototype, mouse.prototype, wheel.prototype))
}
