//! DOM NodeList and the indexed properties of Web IDL legacy platform objects.

use js_engine::{Args, Attributes, Context, Descriptor, Field, Gc, Intrinsic, JsResult, Key, Lease, List,
    Object, ObjectKind, Symbol, Value, cell, constant, getter, method};
use super::{ChildNode, Document, PROPERTY, index, nodes, wrap, wrap_handle};
use web_dom::Node;

// A live list traces its parent and consults the current child links on every
// access. A snapshot traces the original nodes in their original order.
cell! { struct NodeList: Object { owner: Value, properties: Value } }
cell! { struct Snapshot: NodeList { handles: List<Gc<Node>> } }

pub(super) fn install(cx: &Context, prototype: Value) -> JsResult<()> {
    cx.install(prototype, &[
        constant(Symbol::ToStringTag, "NodeList"),
        getter("length", |cx, args| Ok(Value::number(length(cx, args.this())? as f64))).attributes(PROPERTY),
        method("item", 1, item).attributes(Attributes::ORDINARY),
    ])?;
    // Web IDL value iterables use the realm's generic Array operations.
    let values = cx.intrinsic(Intrinsic::ArrayPrototypeValues);
    for (name, function) in [
        ("entries", cx.intrinsic(Intrinsic::ArrayPrototypeEntries)),
        ("keys", cx.intrinsic(Intrinsic::ArrayPrototypeKeys)),
        ("values", values),
        ("forEach", cx.get(cx.intrinsic(Intrinsic::ArrayPrototype), cx.key("forEach")?)?),
    ] {
        nodes::define(cx, prototype, name, function, Attributes::ORDINARY)?;
    }
    if !cx.define_property(prototype, cx.well_known(Symbol::Iterator)?, Descriptor::data(values, Attributes::METHOD))? {
        return Err(cx.type_error("Cannot define NodeList iterator"));
    }
    Ok(())
}

fn base(cx: &Context, document: Gc<Document>, owner: Value) -> JsResult<NodeList> {
    let prototype = document.borrow().expect("the owner traces its document").list_prototype.get();
    let object = cx.object_base(prototype, Some(&INDEXED))?;
    Ok(NodeList::new(object, owner, cx.object_with_prototype(Value::null())?))
}

pub(super) fn snapshot(cx: &Context, document: Gc<Document>, handles: List<Gc<Node>>) -> JsResult<Value> {
    let list = base(cx, document, document.into())?;
    Ok(cx.heap().try_alloc(Snapshot::new(list, handles))?.into())
}

fn cached(cx: &Context, owner: Value, document: Gc<Document>, slot: &Field<Value>) -> JsResult<Value> {
    let existing = slot.get();
    if !existing.same_bits(Value::undefined()) { return Ok(existing); }
    let list = cx.heap().try_alloc(base(cx, document, owner)?)?.into();
    slot.set(list);
    Ok(list)
}

pub(super) fn children(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let owner = args.this();
    if let Some(document) = owner.downcast::<Document>() {
        let root = document.borrow().expect("the document is the receiver");
        cached(cx, owner, document, &root.child_nodes)
    } else {
        let child = owner.downcast::<ChildNode>().and_then(Gc::borrow).ok_or_else(|| cx.type_error("Illegal invocation"))?;
        cached(cx, owner, child.document.get(), &child.child_nodes)
    }
}

fn receiver(cx: &Context, value: Value) -> JsResult<Lease<NodeList>> {
    value.downcast::<NodeList>().and_then(Gc::borrow).ok_or_else(|| cx.type_error("Illegal invocation"))
}

fn length(cx: &Context, value: Value) -> JsResult<usize> {
    if let Some(list) = value.downcast::<Snapshot>().and_then(Gc::borrow) {
        return Ok(list.handles.get().len());
    }
    let (document, parent) = nodes::position(cx, receiver(cx, value)?.owner.get())?;
    let index = index(document);
    let children = index.children(parent).map_err(|_| cx.range_error("Invalid DOM child"))?;
    Ok(children.len())
}

fn lookup(cx: &Context, value: Value, position: usize) -> JsResult<Option<Value>> {
    let list = receiver(cx, value)?;
    if let Some(snapshot) = value.downcast::<Snapshot>().and_then(Gc::borrow) {
        let document = super::document_receiver(cx, list.owner.get())?;
        return snapshot.handles.get().get(position).map(|handle| wrap_handle(cx, document, handle)).transpose();
    }
    let (document, parent) = nodes::position(cx, list.owner.get())?;
    let index = index(document);
    let invalid = |_| cx.range_error("Invalid DOM child");
    let number = index.children(parent).map_err(invalid)?.nth(position).transpose().map_err(invalid)?.map(|(id, _)| id);
    number.map(|n| wrap(cx, document, Some(n))).transpose()
}

fn item(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    receiver(cx, args.this())?;
    if args.count() == 0 { return Err(cx.type_error("1 argument required, but only 0 present")); }
    // Web IDL unsigned long truncates toward zero and wraps modulo 2^32.
    let integer = cx.to_integer_or_infinity(args.get(0))?;
    let position = integer.rem_euclid(4294967296.0) as u32;
    Ok(lookup(cx, args.this(), position as usize)?.unwrap_or(Value::null()))
}

// Non-index properties use an ordinary backing object for storage. The
// engine still performs inherited lookup and accessor calls on the list.
static INDEXED: ObjectKind = ObjectKind {
    own_property: Some(|cx, value, key| {
        if let Some(i) = key.as_index() {
            let attributes = Attributes { writable: false, ..Attributes::ORDINARY };
            return Ok(lookup(cx, value, i as usize)?.map(|item| Descriptor::data(item, attributes)));
        }
        cx.own_property(receiver(cx, value)?.properties.get(), key)
    }),
    define_property: Some(|cx, value, key, descriptor| {
        if key.as_index().is_some() { return Ok(false); }
        cx.define_property(receiver(cx, value)?.properties.get(), key, descriptor)
    }),
    delete: Some(|cx, value, key| {
        if let Some(i) = key.as_index() { return Ok(i as usize >= length(cx, value)?); }
        cx.delete(receiver(cx, value)?.properties.get(), key)
    }),
    own_keys: Some(|cx, value| {
        let keys = cx.heap().list_of();
        for i in 0..length(cx, value)? {
            cx.poll()?;
            keys.push(cx.heap(), Key::index(i as u32).expect("DOM node count fits an array index"))?;
        }
        let names = cx.own_keys(receiver(cx, value)?.properties.get())?;
        for i in 0..names.len() {
            cx.poll()?;
            keys.push(cx.heap(), names.get(i).expect("the own key list is unchanged"))?;
        }
        Ok(keys)
    }),
    prevent_extensions: Some(|_, _| Ok(false)),
    has: None, get: None, set: None, prototype: None, set_prototype: None, is_extensible: None,
};
