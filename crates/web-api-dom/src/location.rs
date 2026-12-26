//! HTML Location exposes the serialized URL committed by the browser.

use js_engine::{Args, Attributes, Context, Descriptor, Gc, Intrinsic, JsResult, Object, Symbol,
    Value, accessor, cell, constant, getter, method};
use super::{document_receiver, nodes};

cell! { pub(super) struct Location: Object { href: Value } }

fn document_location(cx: &Context, value: Value) -> JsResult<Gc<Location>> {
    let document = document_receiver(cx, value)?.borrow().expect("the document receiver is rooted");
    document.location.get().ok_or_else(|| cx.unsupported("document address"))
}

pub(super) fn url(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let location = document_location(cx, args.this())?;
    Ok(location.borrow().expect("the document traces its location").href.get())
}

fn receiver(cx: &Context, args: Args<'_>) -> JsResult<Gc<Location>> {
    args.this().downcast::<Location>().ok_or_else(|| cx.type_error("Illegal invocation"))
}

fn href(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    Ok(receiver(cx, args)?.borrow().expect("the location receiver is rooted").href.get())
}

fn component(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    receiver(cx, args)?;
    Err(cx.unsupported("location URL component"))
}

fn navigate(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    cx.to_string(args.get(0))?;
    Err(cx.unsupported("location navigation"))
}

fn set_href(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    receiver(cx, args)?;
    navigate(cx, args)
}

fn assign(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    receiver(cx, args)?;
    if args.count() == 0 { return Err(cx.type_error("URL required")); }
    navigate(cx, args)
}

pub(super) fn create(cx: &Context, url: &str) -> JsResult<Gc<Location>> {
    let interface = nodes::interface(cx, "Location", None, |cx, _| Err(cx.type_error("Illegal constructor")))?;
    cx.install(interface.prototype, &[constant(Symbol::ToStringTag, "Location")])?;
    let base = cx.object_base(interface.prototype, None)?;
    let location = cx.heap().try_alloc(Location::new(base, cx.string(url)?))?;
    let target = location.into();
    cx.install(target, &[
        accessor("href", Some(href), Some(set_href)).attributes(Attributes::ENUMERABLE),
        method("toString", 0, href).attributes(Attributes::ENUMERABLE),
        method("assign", 1, assign).attributes(Attributes::ENUMERABLE),
        method("replace", 1, assign).attributes(Attributes::ENUMERABLE),
        method("reload", 0, |cx, args| {
            receiver(cx, args)?;
            Err(cx.unsupported("location navigation"))
        }).attributes(Attributes::ENUMERABLE),
        getter("origin", component).attributes(Attributes::ENUMERABLE),
    ])?;
    for key in ["protocol", "host", "hostname", "port", "pathname", "search", "hash"] {
        cx.install(target, &[accessor(key, Some(component), Some(set_href)).attributes(Attributes::ENUMERABLE)])?;
    }
    // HTML's Location exotic object pins both conversion hooks as own properties.
    let value_of = cx.get(cx.intrinsic(Intrinsic::ObjectPrototype), cx.key("valueOf")?)?;
    nodes::define(cx, target, "valueOf", value_of, Attributes::CONSTANT)?;
    let empty = Descriptor::data(Value::undefined(), Attributes::CONSTANT);
    if !cx.define_property(target, cx.well_known(Symbol::ToPrimitive)?, empty)? {
        return Err(cx.type_error("Cannot define Location conversion hook"));
    }
    Ok(location)
}

fn window_receiver(cx: &Context, args: Args<'_>) -> JsResult<()> {
    let value = args.this();
    if value.same_bits(cx.global_this()) || value.same_bits(cx.global())
        || value.same_bits(Value::undefined()) || value.same_bits(Value::null()) {
        return Ok(());
    }
    Err(cx.type_error("Illegal invocation"))
}

pub(super) fn install(cx: &Context, document: Value) -> JsResult<()> {
    cx.install(document, &[accessor("location",
        Some(|cx, args| Ok(document_location(cx, args.this())?.into())),
        Some(|cx, args| {
            document_receiver(cx, args.this())?;
            navigate(cx, args)
        }),
    ).attributes(Attributes::ENUMERABLE)])?;
    let get = cx.native_function(|cx, args| {
        window_receiver(cx, args)?;
        Ok(document_location(cx, args.captured(0))?.into())
    }, &[document])?;
    let set = cx.native_function(|cx, args| {
        window_receiver(cx, args)?;
        navigate(cx, args)
    }, &[])?;
    cx.name_function(get, "get location", 0)?;
    cx.name_function(set, "set location", 1)?;
    let descriptor = Descriptor {
        get: Some(get), set: Some(set), enumerable: Some(true), configurable: Some(false),
        ..Descriptor::default()
    };
    if !cx.define_property(cx.global(), cx.key("location")?, descriptor)? {
        return Err(cx.type_error("Cannot redefine property: location"));
    }
    Ok(())
}
