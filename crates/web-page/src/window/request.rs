//! XMLHttpRequest for asynchronous text GETs. The page owns pending work,
//! including extracted requests, until the browser supplies a terminal reply.

use crate::{Error, MAX_PAGE_BYTES, MAX_REQUESTS, scripts};
use js_engine::{Args, Attributes, Context, Descriptor, Function, Gc, JsResult, Lease, List, Object,
    Realm, Symbol, Value, cell};
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};
use web_protocol::RequestState;

/// A GET awaiting browser authorization and resolution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextRequest {
    /// Opaque identifier for exactly one reply on the originating page.
    pub serial: NonZeroU64,
    /// Untrusted URL reference, nonempty, at most 4096 UTF-8 bytes, without controls.
    pub reference: String,
}

/// A completed HTTP response, including HTTP error statuses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TextResponse<'a> {
    /// Final status in 200..=599.
    pub status: u16,
    /// Decoded response body, at most 16 MiB in UTF-8.
    pub text: &'a str,
}

/// Transport or policy failure. No status or body is revealed to the page.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NetworkError;

impl std::fmt::Display for NetworkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("network error")
    }
}

impl std::error::Error for NetworkError {}

const MAX_OUTSTANDING: usize = 64;
const UNSENT: u8 = 0;
const OPENED: u8 = 1;
const HEADERS_RECEIVED: u8 = 2;
const LOADING: u8 = 3;
const DONE: u8 = 4;

// Process-wide uniqueness prevents an old reply matching a new document's
// first request. No request data or window identity escapes through this counter.
static NEXT: AtomicU64 = AtomicU64::new(1);

cell! { pub(crate) struct Queue {
    slots: List<Gc<Slot>>, requests_left: usize, bytes_left: usize, exception: Value
} }

// A taken slot whose target was cleared absorbs exactly one stale reply.
// It must never keep an aborted request or its handlers alive.
cell! { struct Slot { serial: u64, taken: bool, target: Value } }

cell! { struct Xhr: Object {
    queue: Gc<Queue>, serial: u64, reference: Value, state: u8, status: u16, text: Value,
    response_type: Value, handlers: List
} }

impl Queue {
    pub(crate) fn pending(&self) -> bool { !self.slots.get().is_empty() }

    // Parser loads share the document budget. A browser can only extract
    // requests once parsing finishes, so no response bytes have been spent.
    pub(crate) fn charge_load(&self, requests: usize, bytes: usize) -> Result<(), Error> {
        let issued = MAX_REQUESTS - self.requests_left.get();
        self.requests_left.set(requests.checked_sub(issued).ok_or(Error::Limit)?);
        self.bytes_left.set(bytes);
        Ok(())
    }

    fn find(&self, predicate: impl Fn(&Slot) -> bool) -> Option<(usize, Lease<Slot>)> {
        let slots = self.slots.get();
        for i in 0..slots.len() {
            let slot = slots.get(i)?.borrow()?;
            if predicate(&slot) { return Some((i, slot)); }
        }
        None
    }

    fn remove(&self, index: usize) {
        let slots = self.slots.get();
        for i in index + 1..slots.len() {
            slots.set(i - 1, slots.get(i).expect("occupied queue slot"));
        }
        slots.truncate(slots.len() - 1);
    }

    pub(crate) fn take(&self, cx: &Context) -> Result<Option<TextRequest>, Error> {
        scripts::poll(cx)?;
        let Some((_, slot)) = self.find(|slot| !slot.taken.get()) else { return Ok(None); };
        let xhr = slot.target.get().downcast::<Xhr>().and_then(Gc::borrow).ok_or(Error::Limit)?;
        let reference = cx.with_str(xhr.reference.get(), String::from_utf16)
            .map_err(|_| scripts::failure(cx, "request reference"))?.map_err(|_| Error::Failed("request encoding"))?;
        let serial = NonZeroU64::new(slot.serial.get()).expect("serials start at one");
        slot.taken.set(true);
        Ok(Some(TextRequest { serial, reference }))
    }

    fn taken(&self, serial: NonZeroU64) -> Option<(usize, Lease<Slot>)> {
        self.find(|slot| slot.serial.get() == serial.get() && slot.taken.get())
    }

    pub(crate) fn state(&self, cx: &Context, serial: NonZeroU64) -> Result<RequestState, Error> {
        scripts::poll(cx)?;
        let (_, slot) = self.taken(serial).ok_or(Error::Failed("unexpected request check"))?;
        Ok(if slot.target.get().same_bits(Value::undefined()) { RequestState::Aborted } else { RequestState::Live })
    }

    pub(crate) fn complete(&self, cx: &Context, realm: Gc<Realm>, serial: NonZeroU64,
        result: Result<TextResponse<'_>, NetworkError>) -> Result<(), Error> {
        scripts::poll(cx)?;
        let (index, slot) = self.taken(serial).ok_or(Error::Failed("unexpected request completion"))?;
        if let Ok(response) = result {
            if !(200..=599).contains(&response.status) { return Err(Error::Failed("invalid response status")); }
            if response.text.len() > web_protocol::MAX_RESOURCE { return Err(Error::Limit); }
            self.bytes_left.set(self.bytes_left.get().checked_sub(response.text.len()).ok_or(Error::Limit)?);
        }
        self.remove(index);
        let target = slot.target.get();
        if target.same_bits(Value::undefined()) { return Ok(()); }
        cx.in_realm(realm, || {
            let xhr = receiver(cx, target)?;
            if let Ok(response) = result {
                let text = cx.string(response.text)?;
                xhr.status.set(response.status);
                xhr.change(cx, target, HEADERS_RECEIVED)?;
                if xhr.serial.get() != serial.get() { return Ok(()); }
                xhr.text.set(text);
                if !response.text.is_empty() {
                    xhr.change(cx, target, LOADING)?;
                    if xhr.serial.get() != serial.get() { return Ok(()); }
                }
            }
            xhr.serial.set(0);
            xhr.finish(cx, target, if result.is_ok() { Event::Load } else { Event::Error })
        }).map_err(|_| scripts::failure(cx, "request completion"))
    }
}

#[derive(Clone, Copy)]
enum Event { Change, Load, Error, Abort, End, Start }

impl Event {
    fn name(self) -> &'static str {
        match self {
            Self::Change => "readystatechange",
            Self::Load => "load",
            Self::Error => "error",
            Self::Abort => "abort",
            Self::End => "loadend",
            Self::Start => "loadstart",
        }
    }
}

fn receiver(cx: &Context, target: Value) -> JsResult<Lease<Xhr>> {
    target.downcast::<Xhr>().and_then(Gc::borrow).ok_or_else(|| cx.type_error("Illegal invocation"))
}

impl Xhr {
    fn queue(&self) -> Lease<Queue> { self.queue.get().borrow().expect("the request traces its queue") }

    fn invalid_state(&self, cx: &Context) -> JsResult<Value> {
        let ctor = self.queue().exception.get();
        let error = cx.construct(ctor, &[cx.string("Invalid request state")?, cx.string("InvalidStateError")?], ctor)?;
        Err(cx.throw(error))
    }

    fn detach(&self) {
        let serial = self.serial.get();
        if serial == 0 { return; }
        let queue = self.queue();
        // During response events the slot is already removed. Changing
        // serial still stops the remaining steps of that completion.
        if let Some((i, slot)) = queue.find(|slot| slot.serial.get() == serial) {
            if slot.taken.get() { slot.target.set(Value::undefined()); }
            else { queue.remove(i); }
        }
        self.serial.set(0);
    }

    fn fire(&self, cx: &Context, target: Value, event: Event) -> JsResult<()> {
        cx.poll()?;
        let handler = self.handlers.get().get(event as usize).expect("initialized event handler");
        if !cx.is_callable(handler) { return Ok(()); }
        let object = cx.object()?;
        cx.define(object, cx.key("type")?, cx.string(event.name())?)?;
        cx.define(object, cx.key("target")?, target)?;
        cx.define(object, cx.key("currentTarget")?, target)?;
        if let Err(error) = cx.call(handler, target, &[object]) { error.exception()?; }
        scripts::checkpoint(cx)?;
        Ok(())
    }

    fn change(&self, cx: &Context, target: Value, state: u8) -> JsResult<()> {
        self.state.set(state);
        self.fire(cx, target, Event::Change)
    }

    fn finish(&self, cx: &Context, target: Value, event: Event) -> JsResult<()> {
        self.change(cx, target, DONE)?;
        self.fire(cx, target, event)?;
        self.fire(cx, target, Event::End)
    }
}

fn construct(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    if args.new_target().same_bits(Value::undefined()) { return Err(cx.type_error("XMLHttpRequest requires new")); }
    let prototype = cx.get(args.new_target(), cx.key("prototype")?)?;
    let prototype = if prototype.downcast::<Object>().is_some() { prototype } else { args.captured(0) };
    let queue = args.captured(1).downcast::<Queue>().expect("constructor captures a queue");
    let handlers = cx.list();
    for _ in 0..=Event::Start as usize { handlers.push(cx.heap(), Value::null())?; }
    let empty = cx.string("")?;
    let xhr = Xhr::new(cx.object_base(prototype, None)?, queue, 0, empty, UNSENT, 0, empty, empty, handlers);
    Ok(cx.heap().try_alloc(xhr)?.into())
}

fn open(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let xhr = receiver(cx, args.this())?;
    if args.count() < 2 { return Err(cx.type_error("Expected method and URL")); }
    let method = cx.to_string(args.get(0))?;
    let reference = cx.to_string(args.get(1))?;
    let get = cx.with_str(method, |s| {
        s.len() == 3 && String::from_utf16(s).is_ok_and(|name| name.eq_ignore_ascii_case("GET"))
    })?;
    if !get { return Err(cx.unsupported("XMLHttpRequest method")); }
    if !args.get(2).same_bits(Value::undefined()) && !cx.to_boolean(args.get(2)) {
        return Err(cx.unsupported("synchronous XMLHttpRequest"));
    }
    if args.count() > 3 { return Err(cx.unsupported("XMLHttpRequest credentials")); }
    let valid = cx.with_str(reference, |s| {
        !s.is_empty() && s.len() <= web_protocol::MAX_REFERENCE && String::from_utf16(s)
            .is_ok_and(|url| url.len() <= web_protocol::MAX_REFERENCE && !url.chars().any(char::is_control))
    })?;
    if !valid { return Err(cx.unsupported("XMLHttpRequest URL")); }
    let empty = cx.string("")?;
    xhr.detach();
    xhr.reference.set(reference);
    xhr.status.set(0);
    xhr.text.set(empty);
    if xhr.state.get() != OPENED { xhr.change(cx, args.this(), OPENED)?; }
    Ok(Value::undefined())
}

fn send(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let xhr = receiver(cx, args.this())?;
    let queue = xhr.queue();
    if xhr.state.get() != OPENED || xhr.serial.get() != 0 {
        return xhr.invalid_state(cx);
    }
    if !args.get(0).same_bits(Value::undefined()) && !args.get(0).same_bits(Value::null()) {
        return Err(cx.unsupported("XMLHttpRequest body"));
    }
    let slots = queue.slots.get();
    if slots.len() >= MAX_OUTSTANDING || queue.requests_left.get() == 0 {
        return Err(cx.range_error("XMLHttpRequest limit"));
    }
    let serial = NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| cx.range_error("XMLHttpRequest serial exhausted"))?;
    slots.push(cx.heap(), cx.heap().try_alloc(Slot::new(serial, false, args.this()))?)?;
    queue.requests_left.set(queue.requests_left.get() - 1);
    xhr.serial.set(serial);
    xhr.fire(cx, args.this(), Event::Start)?;
    Ok(Value::undefined())
}

fn abort(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let xhr = receiver(cx, args.this())?;
    if xhr.serial.get() != 0 {
        xhr.detach();
        xhr.text.set(cx.string("")?);
        xhr.status.set(0);
        xhr.finish(cx, args.this(), Event::Abort)?;
    }
    if xhr.state.get() == DONE {
        xhr.state.set(UNSENT);
        xhr.status.set(0);
        xhr.text.set(cx.string("")?);
    }
    Ok(Value::undefined())
}

fn set_response_type(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let xhr = receiver(cx, args.this())?;
    let value = cx.to_string(args.get(0))?;
    if !cx.with_str(value, |s| s.is_empty() || "text".encode_utf16().eq(s.iter().copied()))? {
        return Err(cx.unsupported("XMLHttpRequest response type"));
    }
    if matches!(xhr.state.get(), LOADING | DONE) { return xhr.invalid_state(cx); }
    xhr.response_type.set(value);
    Ok(Value::undefined())
}

fn unsupported(cx: &Context, _: Args<'_>) -> JsResult<Value> {
    Err(cx.unsupported("XMLHttpRequest option"))
}

const PROPERTY: Attributes = Attributes { enumerable: true, ..Attributes::TAG };

macro_rules! handler {
    ($name:literal, $event:ident) => {
        js_engine::accessor($name, Some(|cx, args| {
            let handlers = receiver(cx, args.this())?.handlers.get();
            Ok(handlers.get(Event::$event as usize).expect("initialized handler"))
        }), Some(|cx, args| {
            let xhr = receiver(cx, args.this())?;
            let value = if cx.is_callable(args.get(0)) { args.get(0) } else { Value::null() };
            xhr.handlers.get().set(Event::$event as usize, value);
            Ok(Value::undefined())
        })).attributes(PROPERTY)
    };
}

pub(crate) fn install(cx: &Context) -> JsResult<Gc<Queue>> {
    let exception = cx.get(cx.global(), cx.key("DOMException")?)?;
    let queue = cx.heap().try_alloc(Queue::new(cx.heap().list_of(), MAX_REQUESTS, MAX_PAGE_BYTES, exception))?;
    let proto = cx.object()?;
    let ctor = cx.native_function(construct, &[proto, queue.into()])?;
    ctor.downcast::<Function>().and_then(Gc::borrow).expect("native function").constructible.set(true);
    cx.name_function(ctor, "XMLHttpRequest", 0)?;
    let define = |target, name, value, attrs| {
        if !cx.define_property(target, cx.key(name)?, Descriptor::data(value, attrs))? {
            return Err(cx.type_error("Cannot define XMLHttpRequest property"));
        }
        Ok(())
    };
    define(ctor, "prototype", proto, Attributes::CONSTANT)?;
    define(proto, "constructor", ctor, Attributes::METHOD)?;
    define(cx.global(), "XMLHttpRequest", ctor, Attributes::METHOD)?;
    for (name, state) in [("UNSENT", UNSENT), ("OPENED", OPENED), ("HEADERS_RECEIVED", HEADERS_RECEIVED),
        ("LOADING", LOADING), ("DONE", DONE)] {
        let value = Value::number(f64::from(state));
        define(ctor, name, value, Attributes::ENUMERABLE)?;
        define(proto, name, value, Attributes::ENUMERABLE)?;
    }
    cx.install(proto, &[
        js_engine::constant(Symbol::ToStringTag, "XMLHttpRequest"),
        js_engine::method("open", 2, open).attributes(Attributes::ORDINARY),
        js_engine::method("send", 0, send).attributes(Attributes::ORDINARY),
        js_engine::method("abort", 0, abort).attributes(Attributes::ORDINARY),
        js_engine::getter("readyState", |cx, a| Ok(Value::number(f64::from(receiver(cx, a.this())?.state.get())))).attributes(PROPERTY),
        js_engine::getter("status", |cx, a| Ok(Value::number(f64::from(receiver(cx, a.this())?.status.get())))).attributes(PROPERTY),
        js_engine::getter("responseText", |cx, a| Ok(receiver(cx, a.this())?.text.get())).attributes(PROPERTY),
        js_engine::getter("response", |cx, a| Ok(receiver(cx, a.this())?.text.get())).attributes(PROPERTY),
        js_engine::accessor("responseType", Some(|cx, a| Ok(receiver(cx, a.this())?.response_type.get())),
            Some(set_response_type)).attributes(PROPERTY),
        handler!("onreadystatechange", Change),
        handler!("onload", Load),
        handler!("onerror", Error),
        handler!("onabort", Abort),
        handler!("onloadend", End),
        handler!("onloadstart", Start),
        js_engine::accessor("timeout", Some(unsupported), Some(unsupported)).attributes(PROPERTY),
        js_engine::accessor("withCredentials", Some(unsupported), Some(unsupported)).attributes(PROPERTY),
        js_engine::accessor("onprogress", Some(unsupported), Some(unsupported)).attributes(PROPERTY),
        js_engine::accessor("ontimeout", Some(unsupported), Some(unsupported)).attributes(PROPERTY),
        js_engine::getter("upload", unsupported).attributes(PROPERTY),
        js_engine::getter("responseXML", unsupported).attributes(PROPERTY),
        js_engine::getter("responseURL", unsupported).attributes(PROPERTY),
        js_engine::getter("statusText", unsupported).attributes(PROPERTY),
        js_engine::unsupported_method("setRequestHeader", 2, "XMLHttpRequest headers"),
        js_engine::unsupported_method("getResponseHeader", 1, "XMLHttpRequest headers"),
        js_engine::unsupported_method("getAllResponseHeaders", 0, "XMLHttpRequest headers"),
        js_engine::unsupported_method("overrideMimeType", 1, "XMLHttpRequest MIME type"),
        js_engine::unsupported_method("addEventListener", 2, "XMLHttpRequest event listeners"),
        js_engine::unsupported_method("dispatchEvent", 1, "XMLHttpRequest event listeners"),
        js_engine::unsupported_method("removeEventListener", 2, "XMLHttpRequest event listeners"),
    ])?;
    Ok(queue)
}

#[test]
fn matching_serial_before_extraction_is_rejected() {
    let cx = Context::new(16 << 20, false).unwrap();
    let tree = web_dom::Tree::new(&cx).unwrap();
    let window = scripts::Scripts::new(&cx, &tree).unwrap();
    window.execute(&cx, "var x = new XMLHttpRequest(); x.open('GET', '/'); x.send()", None).unwrap();
    let queue = window.requests();
    let (_, slot) = queue.find(|_| true).unwrap();
    let serial = NonZeroU64::new(slot.serial.get()).unwrap();
    assert!(matches!(queue.state(&cx, serial), Err(Error::Failed(_))));
    let result = queue.complete(&cx, window.realm(), serial, Err(NetworkError));
    assert!(matches!(result, Err(Error::Failed(_))));
    assert_eq!(queue.take(&cx).unwrap().unwrap().serial, serial);
    assert_eq!(queue.state(&cx, serial), Ok(RequestState::Live));
}
