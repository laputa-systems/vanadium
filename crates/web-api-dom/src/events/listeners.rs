use js_engine::{Args, Context, Gc, JsResult, Lease, Object, Value, cell};
use super::{Event, EventTarget};

cell! { pub(crate) struct Listener {
    name: Value, callback: Value, capture: bool, once: bool, passive: bool,
    removed: bool, next: Option<Gc<Listener>>
} }

// Removed registrations may survive in an invocation snapshot. Only the
// target's linked list represents the current listeners.
pub(super) fn count(cx: &Context, target: &EventTarget) -> JsResult<usize> {
    let mut count = 0;
    let mut next = target.first.get();
    while let Some(handle) = next {
        cx.poll()?;
        let listener = handle.borrow().expect("the target traces registered listeners");
        next = listener.next.get();
        count += 1;
    }
    Ok(count)
}

struct Registration {
    target: Lease<EventTarget>,
    name: Value,
    callback: Value,
    capture: bool,
}

fn receiver(cx: &Context, value: Value) -> JsResult<Lease<EventTarget>> {
    let object = if absent(value) || value.same_bits(cx.global_this()) { cx.global() } else { value };
    object.downcast::<EventTarget>().and_then(Gc::borrow).ok_or_else(|| cx.type_error("Illegal invocation"))
}

fn registration(cx: &Context, args: Args<'_>) -> JsResult<Registration> {
    let target = receiver(cx, args.this())?;
    if args.count() < 2 { return Err(cx.type_error("Expected event type and listener")); }
    let name = cx.to_string(args.get(0))?;
    let callback = args.get(1);
    if !absent(callback) && callback.downcast::<Object>().is_none() {
        return Err(cx.type_error("Expected an event listener object"));
    }
    let options = args.get(2);
    let capture = if options.downcast::<Object>().is_some() {
        cx.to_boolean(cx.get(options, cx.key("capture")?)?)
    } else { cx.to_boolean(options) };
    Ok(Registration { target, name, callback, capture })
}

fn absent(callback: Value) -> bool {
    callback.same_bits(Value::undefined()) || callback.same_bits(Value::null())
}

fn matches(cx: &Context, listener: &Listener, name: Value, callback: Value, capture: bool) -> bool {
    listener.capture.get() == capture && listener.callback.get().same_bits(callback)
        && cx.strict_equals(listener.name.get(), name)
}

fn passive_root(cx: &Context, value: Value) -> JsResult<bool> {
    if absent(value) || value.same_bits(cx.global_this()) || value.same_bits(cx.global())
        || value.downcast::<crate::Document>().is_some() {
        return Ok(true);
    }
    if value.downcast::<crate::Element>().is_none() { return Ok(false); }
    crate::read_element(cx, value, |element| Ok(matches!(element.tag.as_str(), "body" | "html")))
}

pub(super) fn blocking(cx: &Context, value: Value, name: Value) -> JsResult<bool> {
    if absent(value) { return Ok(false); }
    let target = receiver(cx, value)?;
    let mut next = target.first.get();
    while let Some(handle) = next {
        cx.poll()?;
        let listener = handle.borrow().expect("the target traces registered listeners");
        if !listener.passive.get() && cx.strict_equals(listener.name.get(), name) { return Ok(true); }
        next = listener.next.get();
    }
    Ok(false)
}

pub(super) fn add(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let Registration { target, name, callback, capture } = registration(cx, args)?;
    let options = args.get(2);
    let (once, passive) = if options.downcast::<Object>().is_some() {
        let once = cx.to_boolean(cx.get(options, cx.key("once")?)?);
        let passive = cx.get(options, cx.key("passive")?)?;
        let signal = cx.get(options, cx.key("signal")?)?;
        if !signal.same_bits(Value::undefined()) {
            if signal.downcast::<Object>().is_none() { return Err(cx.type_error("Expected AbortSignal")); }
            return Err(cx.unsupported("AbortSignal event listener"));
        }
        (once, passive)
    } else { (false, Value::undefined()) };
    if absent(callback) { return Ok(Value::undefined()); }
    let passive = if passive.same_bits(Value::undefined()) {
        cx.with_str(name, |units| units.iter().copied().eq("wheel".encode_utf16()))? && passive_root(cx, args.this())?
    } else { cx.to_boolean(passive) };
    let mut next = target.first.get();
    let mut tail = None;
    while let Some(handle) = next {
        cx.poll()?;
        let listener = handle.borrow().expect("the target traces registered listeners");
        if matches(cx, &listener, name, callback, capture) { return Ok(Value::undefined()); }
        next = listener.next.get();
        tail = Some(listener);
    }
    let listener = cx.heap().try_alloc(Listener::new(name, callback, capture, once, passive, false, None))?;
    if let Some(last) = tail { last.next.set(Some(listener)); }
    else { target.first.set(Some(listener)); }
    Ok(Value::undefined())
}

pub(super) fn remove(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let Registration { target, name, callback, capture } = registration(cx, args)?;
    if !absent(callback) { unlink(cx, &target, name, callback, capture)?; }
    Ok(Value::undefined())
}

fn unlink(cx: &Context, target: &EventTarget, name: Value, callback: Value, capture: bool) -> JsResult<()> {
    let mut next = target.first.get();
    let mut previous: Option<Lease<Listener>> = None;
    while let Some(handle) = next {
        cx.poll()?;
        let listener = handle.borrow().expect("the target traces registered listeners");
        next = listener.next.get();
        if matches(cx, &listener, name, callback, capture) {
            listener.removed.set(true);
            listener.next.set(None);
            if let Some(prev) = previous { prev.next.set(next); }
            else { target.first.set(next); }
            break;
        }
        previous = Some(listener);
    }
    Ok(())
}

fn call(cx: &Context, callback: Value, current: Value, event: Value) -> JsResult<Value> {
    if cx.is_callable(callback) {
        cx.call(callback, current, &[event])
    } else {
        let method = cx.get(callback, cx.key("handleEvent")?)?;
        cx.call(method, callback, &[event])
    }
}

pub(super) fn invoke(cx: &Context, event: &Event, value: Value, capture: bool,
    checkpoint: Option<super::Checkpoint>) -> JsResult<()> {
    let current = event.current.get();
    let target = receiver(cx, current)?;
    let mut next = target.first.get();
    if next.is_none() { return Ok(()); }
    // DOM §2.9 clones the list for each invocation. Removals still affect
    // that snapshot, including removal followed by a new registration.
    let snapshot = cx.heap().list_of();
    while let Some(handle) = next {
        cx.poll()?;
        let listener = handle.borrow().expect("the target traces registered listeners");
        next = listener.next.get();
        if listener.capture.get() == capture && cx.strict_equals(listener.name.get(), event.name.get()) {
            snapshot.push(cx.heap(), handle)?;
        }
    }
    for i in 0..snapshot.len() {
        cx.poll()?;
        let listener = snapshot.get(i).and_then(Gc::borrow).expect("the snapshot traces its listeners");
        if listener.removed.get() { continue; }
        let callback = listener.callback.get();
        if listener.once.get() { unlink(cx, &target, event.name.get(), callback, capture)?; }
        event.passive.set(listener.passive.get());
        let result = call(cx, callback, current, value);
        // As for classic scripts, exceptions end this callback. Stops abort dispatch.
        if let Err(error) = result { error.exception()?; }
        if let Some(run_jobs) = checkpoint { run_jobs(cx)?; }
        event.passive.set(false);
        if event.immediate.get() { break; }
    }
    Ok(())
}
