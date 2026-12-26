//! A same-origin WindowProxy forwards to the window of this document.

pub(super) mod navigator;
pub(crate) mod request;
pub(super) mod scroll;
pub(super) mod storage;

#[cfg(test)]
mod tests;

use js_engine::{Args, Attributes, Context, Descriptor, Gc, JsResult, Object, ObjectKind, Value,
    cell};

cell! { struct WindowProxy: Object { window: Value, navigator: Value, storage: Option<Gc<storage::Storage>>, scroll_x: u32, scroll_y: u32 } }

fn target(value: Value) -> Value {
    value.downcast::<WindowProxy>().and_then(Gc::borrow)
        .expect("only a live WindowProxy has the window forwarding methods").window.get()
}

static PROXY: ObjectKind = ObjectKind {
    own_property: Some(|cx, value, key| cx.own_property(target(value), key)),
    define_property: Some(|cx, value, key, desc| cx.define_property(target(value), key, desc)),
    delete: Some(|cx, value, key| cx.delete(target(value), key)),
    has: Some(|cx, value, key| cx.has(target(value), key)),
    get: Some(|cx, value, key, receiver| cx.get_with_receiver(target(value), key, receiver)),
    set: Some(|cx, value, key, new, receiver| cx.set_with_receiver(target(value), key, new, receiver)),
    own_keys: Some(|cx, value| cx.own_keys(target(value))),
    prototype: Some(|cx, value| cx.prototype(target(value))),
    set_prototype: Some(|cx, value, proto| Ok(cx.prototype(target(value))?.same_bits(proto))),
    is_extensible: Some(|_, _| Ok(true)),
    prevent_extensions: Some(|_, _| Ok(false)),
};

fn queue_microtask(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let receiver = args.this();
    if !receiver.same_bits(Value::undefined()) && !receiver.same_bits(Value::null())
        && !receiver.same_bits(cx.global_this()) && !receiver.same_bits(cx.global()) {
        return Err(cx.type_error("Illegal invocation"));
    }
    let callback = args.get(0);
    if !cx.is_callable(callback) { return Err(cx.type_error("Microtask callback must be callable")); }
    cx.enqueue_job(|cx, args| {
        cx.call(args.captured(0), Value::undefined(), &[])?;
        Ok(Value::undefined())
    }, &[callback])?;
    Ok(Value::undefined())
}

pub(super) fn initialize(cx: &Context, identity: navigator::NavigatorIdentity<'_>) -> JsResult<()> {
    let window = web_api_dom::new_window(cx, |cx| super::scripts::checkpoint(cx).map(|_| ()))?;
    let base = cx.object_base(Value::null(), Some(&PROXY))?;
    let proxy = cx.heap().try_alloc(WindowProxy::new(base, window, Value::undefined(), None, 0, 0))?;
    let realm = cx.realm().borrow().expect("the current realm is rooted");
    realm.global.set(window);
    realm.global_this.set(proxy.into());
    js_engine::initialize_standard(cx)?;
    scroll::install(cx)?;
    let navigator = navigator::install(cx, identity)?;
    proxy.borrow().expect("the realm traces its proxy").navigator.set(navigator);
    for name in ["window", "self"] {
        cx.define_property(window, cx.key(name)?, Descriptor::data(proxy.into(), Attributes::ENUMERABLE))?;
    }
    cx.install(window, &[
        js_engine::method("queueMicrotask", 1, queue_microtask).attributes(Attributes::ORDINARY),
    ])
}
