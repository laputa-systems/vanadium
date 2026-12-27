//! DOM §2.7 and §2.9. The host supplies a hit-tested node in the current document.

use js_engine::{Args, Attributes, Context, Field, Gc, JsResult, List, Object, Shared, Symbol, Value,
    cell, constant, getter, method, unsupported_method};
use web_dom::{Data, Node};
use super::{Document, EventTarget, document_receiver, index, node, nodes, wrap};

mod interfaces;
mod listeners;
pub(super) use listeners::Listener;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReadyState { Loading, Interactive, Complete }

type Checkpoint = fn(&Context) -> JsResult<()>;
cell! { pub(super) struct Window: EventTarget { checkpoint: Shared<Checkpoint> } }

/// Create a Window global in a fresh realm.
///
/// Call before installing the standard globals and DOM. The embedder
/// supplies a job checkpoint to run after each listener returns and
/// JavaScript has left the stack.
///
/// # Errors
/// Returns allocation failures and execution stops.
pub fn new_window(cx: &Context, checkpoint: fn(&Context) -> JsResult<()>) -> JsResult<Value> {
    cx.poll()?;
    let object = cx.object_base(cx.intrinsic(js_engine::Intrinsic::ObjectPrototype), None)?;
    Ok(cx.heap().try_alloc(Window::new(EventTarget::new(object, None), Shared::new(checkpoint)))?.into())
}

/// Mouse events accepted from the page loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseKind { Move, Down, Up, Click, DoubleClick }

impl MouseKind {
    fn name(self) -> &'static str {
        match self {
            Self::Move => "mousemove",
            Self::Down => "mousedown",
            Self::Up => "mouseup",
            Self::Click => "click",
            Self::DoubleClick => "dblclick",
        }
    }
}

/// Mouse state in viewport CSS pixels. The host supplies the changed button,
/// pressed-button mask and click count using UI Events conventions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseInput {
    pub kind: MouseKind,
    pub client_x: i32,
    pub client_y: i32,
    pub button: i16,
    pub buttons: u16,
    pub detail: i32,
}

/// Wheel input in CSS pixels from a host hit test at the given scroll offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelInput {
    pub client_x: i32,
    pub client_y: i32,
    pub scroll_x: u32,
    pub scroll_y: u32,
    pub delta_x: f64,
    pub delta_y: f64,
}

cell! { struct Event: Object {
    name: Value, target: Value, current: Value, phase: u8, bubbles: bool, cancelable: bool, composed: bool,
    canceled: bool, stopped: bool, immediate: bool, passive: bool
} }
enum HostEvent { ReadyStateChange, DomContentLoaded, Load, Scroll, Mouse(MouseKind), Wheel }

impl Event {
    fn for_dispatch(cx: &Context, document: &Document, target: Value, kind: HostEvent) -> JsResult<Self> {
        let (name, prototype) = match kind {
            HostEvent::ReadyStateChange => ("readystatechange", document.event_prototype.get()),
            HostEvent::DomContentLoaded => ("DOMContentLoaded", document.event_prototype.get()),
            HostEvent::Load => ("load", document.event_prototype.get()),
            HostEvent::Scroll => ("scroll", document.event_prototype.get()),
            HostEvent::Wheel => ("wheel", document.wheel_prototype.get()),
            HostEvent::Mouse(kind) => (kind.name(), document.mouse_prototype.get()),
        };
        let mouse = matches!(kind, HostEvent::Mouse(_) | HostEvent::Wheel);
        Ok(Self {
            base: cx.object_base(prototype, None)?,
            name: Field::new(cx.string(name)?),
            target: Field::new(target),
            current: Field::new(Value::null()),
            phase: Field::new(0),
            bubbles: Field::new(mouse || matches!(kind, HostEvent::DomContentLoaded | HostEvent::Scroll)),
            cancelable: Field::new(mouse),
            composed: Field::new(mouse),
            canceled: Field::new(false),
            stopped: Field::new(false),
            immediate: Field::new(false),
            passive: Field::new(false),
        })
    }
}

cell! { struct MouseEvent: Event {
    view: Value, client_x: i32, client_y: i32, page_x: f64, page_y: f64,
    button: i16, buttons: u16, detail: i32
} }

cell! { struct WheelEvent: MouseEvent { delta_x: f64, delta_y: f64 } }

const TARGET: &[js_engine::Entry] = &[
    constant(Symbol::ToStringTag, "EventTarget"),
    method("addEventListener", 2, listeners::add).attributes(Attributes::ORDINARY),
    method("removeEventListener", 2, listeners::remove).attributes(Attributes::ORDINARY),
    unsupported_method("dispatchEvent", 1, "script event dispatch").attributes(Attributes::ORDINARY),
];

pub(super) fn install(cx: &Context) -> JsResult<(nodes::Interface, Value, Value, Value)> {
    let target = nodes::interface(cx, "EventTarget", None, interfaces::construct)?;
    cx.defer(target.prototype, TARGET)?;
    let (event, mouse, wheel) = interfaces::install(cx)?;
    Ok((target, event, mouse, wheel))
}

fn current_document(cx: &Context) -> JsResult<Gc<Document>> {
    cx.poll()?;
    let value = cx.own_property(cx.global(), cx.key("document")?)?.and_then(|d| d.value)
        .ok_or_else(|| cx.type_error("No document in this realm"))?;
    document_receiver(cx, value)
}

pub(super) fn ready_state(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let document = document_receiver(cx, args.this())?.borrow().expect("the receiver is rooted");
    cx.string(match *document.readiness.get().get() {
        ReadyState::Loading => "loading",
        ReadyState::Interactive => "interactive",
        ReadyState::Complete => "complete",
    })
}

/// Count live registrations on a node without running script. Include the
/// associated Window once, with the document. Unwrapped nodes have none.
///
/// # Errors
/// Returns an engine stop or an error for an invalid cached wrapper.
pub fn listener_count(cx: &Context, node: &web_dom::Node) -> JsResult<usize> {
    cx.poll()?;
    let wrapper = node.wrapper();
    if wrapper.same_bits(Value::undefined()) { return Ok(0); }
    let target = wrapper.downcast::<EventTarget>().and_then(Gc::borrow)
        .ok_or_else(|| cx.type_error("Invalid event target wrapper"))?;
    let mut count = listeners::count(cx, &target)?;
    if let Some(document) = wrapper.downcast::<Document>().and_then(Gc::borrow)
        && let Some(window) = document.window.get().and_then(Gc::borrow) {
        count += listeners::count(cx, &window.base)?;
    }
    Ok(count)
}

/// Finish parsing once in the current realm. The interactive transition
/// precedes DOMContentLoaded. The complete transition precedes Window load.
///
/// # Errors
/// Fails without an installed document or if execution stops.
pub fn complete(cx: &Context) -> JsResult<()> {
    let handle = current_document(cx)?;
    let document = handle.borrow().expect("the global traces the document");
    if *document.readiness.get().get() != ReadyState::Loading { return Ok(()); }
    let fire = |kind, path| {
        cx.poll()?;
        let event = Event::for_dispatch(cx, &document, handle.into(), kind)?;
        dispatch(cx, handle, path, cx.heap().try_alloc(event)?)
    };
    document.readiness.set(Shared::new(ReadyState::Interactive));
    fire(HostEvent::ReadyStateChange, Path::Document)?;
    fire(HostEvent::DomContentLoaded, Path::Document)?;
    document.readiness.set(Shared::new(ReadyState::Complete));
    fire(HostEvent::ReadyStateChange, Path::Document)?;
    if document.window.get().is_some() {
        // HTML's legacy target override dispatches at Window with target Document.
        fire(HostEvent::Load, Path::Window)?;
    }
    Ok(())
}

/// Dispatch trusted mouse input to an element in the current document.
///
/// The target is the element's current preorder position. A Window created by
/// [`new_window`] runs its job checkpoint after each listener, while the
/// current target and phase are still set. Returns true unless canceled.
/// The page loop handles the final job checkpoint and any default action.
///
/// # Errors
/// Fails without a document, for invalid or non-element targets, or on an
/// engine stop. A listener's ordinary exception ends just that callback.
pub fn dispatch_mouse(cx: &Context, target: usize, input: MouseInput) -> JsResult<bool> {
    dispatch_mouse_at(cx, target, input, 0, 0)
}

fn element_path(cx: &Context, handle: Gc<Document>, target: usize) -> JsResult<List<Gc<Node>>> {
    let tree = index(handle);
    if target >= tree.count() || !matches!(&*node(&tree, target).data(), Data::Element(_)) {
        return Err(cx.range_error("Expected an element in the current document as input target"));
    }
    let path = cx.heap().list_of();
    let mut cursor = target;
    while cursor != 0 {
        cx.poll()?;
        cursor = node(&tree, cursor).parent().filter(|&p| p < cursor)
            .ok_or_else(|| cx.range_error("Invalid DOM parent"))?;
        let ancestor = tree.handle(cursor).map_err(|_| cx.range_error("Invalid DOM ancestor"))?;
        path.push(cx.heap(), ancestor)?;
    }
    Ok(path)
}

/// Dispatch a mouse event with document coordinates relative to a scrolled viewport.
///
/// # Errors
/// As for [`dispatch_mouse`].
pub fn dispatch_mouse_at(cx: &Context, target: usize, input: MouseInput, x: u32, y: u32) -> JsResult<bool> {
    let handle = current_document(cx)?;
    let path = element_path(cx, handle, target)?;
    let document = handle.borrow().expect("the global traces the document");
    let receiver = wrap(cx, handle, Some(target))?;
    let base = Event::for_dispatch(cx, &document, receiver, HostEvent::Mouse(input.kind))?;
    let event = cx.heap().try_alloc(MouseEvent::new(base, cx.global_this(), input.client_x,
        input.client_y, f64::from(input.client_x) + f64::from(x), f64::from(input.client_y) + f64::from(y),
        input.button, input.buttons, input.detail))?;
    dispatch(cx, handle, Path::Nodes(path), event.upcast())
}

/// Deliver a trusted wheel event and return whether a default action remains due.
///
/// With only passive listeners, `scroll` commits and returns the new (x, y)
/// offset in CSS pixels before callbacks. This closure must neither run script
/// nor change the tree. With a blocking listener the caller applies the default
/// action after dispatch unless canceled. In a realm without a [`new_window`]
/// global the event path ends at the document.
///
/// # Errors
/// Rejects invalid targets, non-finite deltas and execution stops. An error
/// after the passive scroll or a listener does not undo earlier effects.
pub fn dispatch_wheel(cx: &Context, target: usize, input: WheelInput,
    scroll: impl FnOnce() -> (u32, u32)) -> JsResult<bool> {
    if !input.delta_x.is_finite() || !input.delta_y.is_finite() {
        return Err(cx.range_error("Invalid wheel delta"));
    }
    let handle = current_document(cx)?;
    let path = element_path(cx, handle, target)?;
    let document = handle.borrow().expect("the global traces the document");
    let receiver = wrap(cx, handle, Some(target))?;
    let base = Event::for_dispatch(cx, &document, receiver, HostEvent::Wheel)?;
    let name = base.name.get();
    let mut blocking = listeners::blocking(cx, receiver, name)?;
    if !blocking && let Some(window) = document.window.get() {
        blocking = listeners::blocking(cx, window.into(), name)?;
    }
    for i in 0..path.len() {
        if blocking { break; }
        cx.poll()?;
        blocking = listeners::blocking(cx, ancestor_wrapper(cx, path, i)?, name)?;
    }
    base.cancelable.set(blocking);
    let mouse = MouseEvent::new(base, cx.global_this(), input.client_x, input.client_y,
        f64::from(input.client_x) + f64::from(input.scroll_x), f64::from(input.client_y) + f64::from(input.scroll_y),
        0, 0, 0);
    let event = cx.heap().try_alloc(WheelEvent::new(mouse, input.delta_x, input.delta_y))?;
    cx.poll()?;
    if !blocking {
        let (x, y) = scroll();
        let wheel = event.borrow().expect("the newly allocated wheel event is live");
        wheel.base.page_x.set(f64::from(input.client_x) + f64::from(x));
        wheel.base.page_y.set(f64::from(input.client_y) + f64::from(y));
    }
    let allowed = dispatch(cx, handle, Path::Nodes(path), event.upcast().upcast())?;
    Ok(blocking && allowed)
}

/// Notify the document and its window after a viewport scroll.
///
/// # Errors
/// Returns an error for a missing document or an engine stop.
pub fn dispatch_scroll(cx: &Context) -> JsResult<()> {
    let handle = current_document(cx)?;
    let document = handle.borrow().expect("the global traces the document");
    let event = Event::for_dispatch(cx, &document, handle.into(), HostEvent::Scroll)?;
    dispatch(cx, handle, Path::Document, cx.heap().try_alloc(event)?)?;
    Ok(())
}

enum Invocation { Capture, TargetCapture, TargetBubble, Bubble }

impl Invocation {
    fn phase(&self) -> u8 {
        match self {
            Self::Capture => 1,
            Self::TargetCapture | Self::TargetBubble => 2,
            Self::Bubble => 3,
        }
    }
}

enum Path { Nodes(List<Gc<Node>>), Document, Window }

// DOM dispatch fixes the path before the first listener. An ancestor can
// acquire its first wrapper and listener during an earlier phase.
fn ancestor_wrapper(cx: &Context, path: List<Gc<Node>>, i: usize) -> JsResult<Value> {
    let node = path.get(i).and_then(Gc::borrow).ok_or_else(|| cx.range_error("Invalid event path"))?;
    Ok(node.wrapper())
}

fn dispatch(cx: &Context, document: Gc<Document>, path: Path, handle: Gc<Event>) -> JsResult<bool> {
    let event = handle.borrow().expect("the newly allocated event is live");
    let value = Value::from(handle);
    cx.install(value, &[getter("isTrusted", interfaces::trusted).attributes(Attributes::ENUMERABLE)])?;
    let window = document.borrow().expect("the global traces the document").window.get();
    let checkpoint = window.and_then(Gc::borrow).map(|w| *w.checkpoint.get().get());
    let invoke = |target, invocation: Invocation| {
        cx.poll()?;
        if event.stopped.get() || Value::undefined().same_bits(target) { return Ok(()); }
        event.phase.set(invocation.phase());
        event.current.set(target);
        let capture = matches!(invocation, Invocation::Capture | Invocation::TargetCapture);
        listeners::invoke(cx, &event, value, capture, checkpoint)
    };
    let deliver = || -> JsResult<()> {
        if matches!(path, Path::Window) {
            invoke(cx.global_this(), Invocation::TargetCapture)?;
            invoke(cx.global_this(), Invocation::TargetBubble)?;
            return cx.poll();
        }
        if window.is_some() { invoke(cx.global_this(), Invocation::Capture)?; }
        if let Path::Nodes(path) = path {
            for i in (0..path.len()).rev() {
                invoke(ancestor_wrapper(cx, path, i)?, Invocation::Capture)?;
            }
        }
        invoke(event.target.get(), Invocation::TargetCapture)?;
        invoke(event.target.get(), Invocation::TargetBubble)?;
        if event.bubbles.get() {
            if let Path::Nodes(path) = path {
                for i in 0..path.len() {
                    invoke(ancestor_wrapper(cx, path, i)?, Invocation::Bubble)?;
                }
            }
            if window.is_some() { invoke(cx.global_this(), Invocation::Bubble)?; }
        }
        cx.poll()
    };
    let result = deliver();
    event.phase.set(0);
    event.current.set(Value::null());
    event.passive.set(false);
    event.stopped.set(false);
    event.immediate.set(false);
    result?;
    Ok(!event.canceled.get())
}
