//! Node bindings for the live tree published by the HTML parser.

use js_engine::{Args, Attributes, Builtin, Context, Descriptor, Function, Gc, JsResult, Object, Symbol,
    Value, accessor, constant, getter, method};
use web_dom::{Data, Node};
use super::{CharacterData, ChildNode, Document, DocumentType, Element, PROPERTY, Child,
    document_receiver, element_sibling, index, node, wrap};

pub(super) struct Prototypes {
    pub event: Value,
    pub mouse: Value,
    pub wheel: Value,
    pub document: Value,
    pub element: Value,
    pub text: Value,
    pub comment: Value,
    pub doctype: Value,
    pub list: Value,
}

pub(super) struct Interface {
    pub prototype: Value,
    pub constructor: Value,
}

pub(super) fn define(cx: &Context, object: Value, key: &str, value: Value, attributes: Attributes) -> JsResult<()> {
    if !cx.define_property(object, cx.key(key)?, Descriptor::data(value, attributes))? {
        return Err(cx.type_error("Cannot define DOM interface property"));
    }
    Ok(())
}

fn illegal(cx: &Context, _: Args<'_>) -> JsResult<Value> {
    Err(cx.type_error("Illegal constructor"))
}

fn detached(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    if args.new_target().same_bits(Value::undefined()) { return Err(cx.type_error("Constructor requires new")); }
    Err(cx.unsupported("detached DOM nodes"))
}

pub(super) fn interface(cx: &Context, name: &'static str, parent: Option<&Interface>, create: Builtin) -> JsResult<Interface> {
    let constructor = cx.native_function(create, &[])?;
    constructor.downcast::<Function>().and_then(Gc::borrow).expect("native function").constructible.set(true);
    cx.name_function(constructor, name, 0)?;
    let prototype = if let Some(parent) = parent {
        if !cx.set_prototype(constructor, parent.constructor)? {
            return Err(cx.type_error("Cannot extend DOM interface"));
        }
        cx.object_with_prototype(parent.prototype)?
    } else {
        cx.object()?
    };
    define(cx, constructor, "prototype", prototype, Attributes::CONSTANT)?;
    define(cx, prototype, "constructor", constructor, Attributes::METHOD)?;
    define(cx, cx.global(), name, constructor, Attributes::METHOD)?;
    Ok(Interface { constructor, prototype })
}

const NODE: &[js_engine::Entry] = &[
    constant(Symbol::ToStringTag, "Node"),
    getter("nodeType", node_type).attributes(PROPERTY),
    getter("nodeName", node_name).attributes(PROPERTY),
    getter("ownerDocument", owner).attributes(PROPERTY),
    getter("isConnected", connected).attributes(PROPERTY),
    getter("parentNode", |cx, args| relative(cx, args, Relative::Parent)).attributes(PROPERTY),
    getter("parentElement", |cx, args| relative(cx, args, Relative::ParentElement)).attributes(PROPERTY),
    getter("childNodes", super::lists::children).attributes(PROPERTY),
    getter("firstChild", |cx, args| relative(cx, args, Relative::First)).attributes(PROPERTY),
    getter("lastChild", |cx, args| relative(cx, args, Relative::Last)).attributes(PROPERTY),
    getter("previousSibling", |cx, args| relative(cx, args, Relative::Previous)).attributes(PROPERTY),
    getter("nextSibling", |cx, args| relative(cx, args, Relative::Next)).attributes(PROPERTY),
    accessor("textContent", Some(text_content), Some(set_text_content)).attributes(PROPERTY),
    accessor("nodeValue", Some(node_value), Some(set_node_value)).attributes(PROPERTY),
    method("contains", 1, contains).attributes(Attributes::ORDINARY),
    method("getRootNode", 0, root).attributes(Attributes::ORDINARY),
    method("hasChildNodes", 0, |cx, args| relative(cx, args, Relative::Any)).attributes(Attributes::ORDINARY),
    method("appendChild", 1, mutate_child).attributes(Attributes::ORDINARY),
    method("removeChild", 1, mutate_child).attributes(Attributes::ORDINARY),
    method("insertBefore", 2, |cx, args| mutate_pair(cx, args, Mutation::Insert)).attributes(Attributes::ORDINARY),
    method("replaceChild", 2, |cx, args| mutate_pair(cx, args, Mutation::Replace)).attributes(Attributes::ORDINARY),
];

const DOCTYPE: &[js_engine::Entry] = &[
    constant(Symbol::ToStringTag, "DocumentType"),
    getter("name", |cx, args| doctype_field(cx, args, "html")).attributes(PROPERTY),
    getter("publicId", |cx, args| doctype_field(cx, args, "")).attributes(PROPERTY),
    getter("systemId", |cx, args| doctype_field(cx, args, "")).attributes(PROPERTY),
];

const CHARACTER_DATA: &[js_engine::Entry] = &[
    constant(Symbol::ToStringTag, "CharacterData"),
    accessor("data", Some(character_data), Some(set_character_data)).attributes(PROPERTY),
    getter("length", |cx, args| {
        let value = character_data(cx, args)?;
        cx.with_str(value, |units| Value::number(units.len() as f64))
    }).attributes(PROPERTY),
    getter("previousElementSibling", |cx, args| sibling(cx, args, Child::Before)).attributes(PROPERTY),
    getter("nextElementSibling", |cx, args| sibling(cx, args, Child::After)).attributes(PROPERTY),
];

pub(super) fn install(cx: &Context) -> JsResult<Prototypes> {
    let (target, event, mouse, wheel) = super::events::install(cx)?;
    if cx.global().downcast::<super::events::Window>().is_some() {
        let window = interface(cx, "Window", Some(&target), illegal)?;
        cx.install(window.prototype, &[constant(Symbol::ToStringTag, "Window")])?;
        if !cx.set_prototype(cx.global(), window.prototype)? {
            return Err(cx.type_error("Cannot initialize Window prototype"));
        }
    }
    let base = interface(cx, "Node", Some(&target), illegal)?;
    for (i, key) in [
        "ELEMENT_NODE", "ATTRIBUTE_NODE", "TEXT_NODE", "CDATA_SECTION_NODE", "ENTITY_REFERENCE_NODE",
        "ENTITY_NODE", "PROCESSING_INSTRUCTION_NODE", "COMMENT_NODE", "DOCUMENT_NODE", "DOCUMENT_TYPE_NODE",
        "DOCUMENT_FRAGMENT_NODE", "NOTATION_NODE",
    ].into_iter().enumerate() {
        for target in [base.constructor, base.prototype] {
            define(cx, target, key, Value::number((i + 1) as f64), Attributes::ENUMERABLE)?;
        }
    }
    cx.defer(base.prototype, NODE)?;
    let document = interface(cx, "Document", Some(&base), detached)?.prototype;
    let element = interface(cx, "Element", Some(&base), illegal)?.prototype;
    let doctype = interface(cx, "DocumentType", Some(&base), illegal)?.prototype;
    cx.defer(doctype, DOCTYPE)?;
    let data = interface(cx, "CharacterData", Some(&base), illegal)?;
    cx.defer(data.prototype, CHARACTER_DATA)?;
    let text = interface(cx, "Text", Some(&data), detached)?.prototype;
    let comment = interface(cx, "Comment", Some(&data), detached)?.prototype;
    cx.install(text, &[constant(Symbol::ToStringTag, "Text")])?;
    cx.install(comment, &[constant(Symbol::ToStringTag, "Comment")])?;
    let list = interface(cx, "NodeList", None, illegal)?.prototype;
    super::lists::install(cx, list)?;
    Ok(Prototypes { event, mouse, wheel, document, element, text, comment, doctype, list })
}

fn receiver(cx: &Context, value: Value) -> JsResult<(Gc<Document>, js_engine::Lease<Node>)> {
    if let Some(document) = value.downcast::<Document>() {
        return Ok((document, node(&index(document), 0)));
    }
    let child = value.downcast::<ChildNode>().and_then(Gc::borrow).ok_or_else(|| cx.type_error("Illegal invocation"))?;
    Ok((child.document.get(), child.node()))
}

pub(super) fn position(cx: &Context, value: Value) -> JsResult<(Gc<Document>, usize)> {
    let (document, node) = receiver(cx, value)?;
    let number = index(document).position(&node).map_err(|_| cx.range_error("Invalid DOM position"))?;
    Ok((document, number))
}

fn node_type(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let (_, node) = receiver(cx, args.this())?;
    Ok(Value::number(match &*node.data() {
        Data::Element(_) => 1.,
        Data::Text(_) => 3.,
        Data::Comment(_) => 8.,
        Data::Document => 9.,
        Data::Doctype => 10.,
    }))
}

fn node_name(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let (_, node) = receiver(cx, args.this())?;
    match &*node.data() {
        Data::Element(e) => cx.string(&e.tag.to_ascii_uppercase()),
        Data::Text(_) => cx.string("#text"),
        Data::Comment(_) => cx.string("#comment"),
        Data::Document => cx.string("#document"),
        Data::Doctype => cx.string("html"),
    }
}

pub(super) fn doctype(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let document = document_receiver(cx, args.this())?;
    let index = index(document);
    let invalid = |_| cx.range_error("Invalid document child");
    for entry in index.children(0).map_err(invalid)? {
        cx.poll()?;
        let (number, child) = entry.map_err(invalid)?;
        if matches!(&*child.data(), Data::Doctype) { return wrap(cx, document, Some(number)); }
    }
    Ok(Value::null())
}

// Only the bare HTML doctype is admitted by the tokenizer.
fn doctype_field(cx: &Context, args: Args<'_>, value: &str) -> JsResult<Value> {
    if args.this().downcast::<DocumentType>().is_none() { return Err(cx.type_error("Illegal invocation")); }
    cx.string(value)
}

fn owner(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let (document, node) = receiver(cx, args.this())?;
    Ok(if matches!(&*node.data(), Data::Document) { Value::null() } else { document.into() })
}

fn connected(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let (document, number) = position(cx, args.this())?;
    // Every parser-inserted node belongs to this document. Only the
    // checkpointed range is visible to script. There are no detached roots.
    Ok(Value::bool(number < node(&index(document), 0).end()))
}

fn nullish(value: Value) -> bool {
    value.same_bits(Value::null()) || value.same_bits(Value::undefined())
}

fn root(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let (document, _) = receiver(cx, args.this())?;
    let options = args.get(0);
    if !nullish(options) {
        if options.downcast::<Object>().is_none() { return Err(cx.type_error("Expected a dictionary")); }
        // Web IDL reads composed even though this tree has no shadow roots.
        cx.get(options, cx.key("composed")?)?;
    }
    Ok(document.into())
}

fn contains(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let (document, number) = position(cx, args.this())?;
    if args.count() == 0 { return Err(cx.type_error("1 argument required, but only 0 present")); }
    if nullish(args.get(0)) { return Ok(Value::bool(false)); }
    let (owner, target) = position(cx, args.get(0))?;
    // A checkpoint publishes the exclusive end even for currently open ancestors.
    let range = number..node(&index(document), number).end();
    Ok(Value::bool(Value::from(document).same_bits(owner.into()) && range.contains(&target)))
}

enum Relative { Parent, ParentElement, First, Last, Any, Previous, Next }

fn relative(cx: &Context, args: Args<'_>, relation: Relative) -> JsResult<Value> {
    let (document, number) = position(cx, args.this())?;
    let index = index(document);
    let current = node(&index, number);
    let invalid = || cx.range_error("Invalid DOM tree");
    let target = match relation {
        Relative::Parent => current.parent(),
        Relative::ParentElement => current.parent().filter(|&parent| parent != 0),
        Relative::First | Relative::Last | Relative::Any => {
            let mut children = index.children(number).map_err(|_| invalid())?;
            let edge = if matches!(relation, Relative::Last) { children.next_back() } else { children.next() };
            let found = edge.transpose().map_err(|_| invalid())?;
            if matches!(relation, Relative::Any) { return Ok(Value::bool(found.is_some())); }
            found.map(|(id, _)| id)
        }
        Relative::Previous | Relative::Next => {
            let Some(parent) = current.parent() else { return Ok(Value::null()); };
            if parent >= number { return Err(invalid()); }
            if matches!(relation, Relative::Next) {
                let end = current.end();
                if end <= number || end > index.count() { return Err(invalid()); }
                (end < node(&index, parent).end()).then_some(end)
            } else if number == parent + 1 {
                None
            } else {
                // The preceding entry is the last descendant of the previous
                // sibling. Climb toward the shared parent without recursion.
                let mut previous = number - 1;
                loop {
                    cx.poll()?;
                    let up = node(&index, previous).parent().ok_or_else(invalid)?;
                    if up == parent { break Some(previous); }
                    if up < parent || up >= previous { return Err(invalid()); }
                    previous = up;
                }
            }
        }
    };
    wrap(cx, document, target)
}

fn character(cx: &Context, args: Args<'_>) -> JsResult<js_engine::Lease<ChildNode>> {
    args.this().downcast::<CharacterData>().map(Gc::upcast).and_then(Gc::borrow)
        .ok_or_else(|| cx.type_error("Illegal invocation"))
}

fn sibling(cx: &Context, args: Args<'_>, query: fn(usize) -> Child) -> JsResult<Value> {
    let item = character(cx, args)?;
    element_sibling(cx, &item, query)
}

fn character_data(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let item = character(cx, args)?;
    let data = item.node().data();
    match &*data {
        Data::Text(text) | Data::Comment(text) => cx.string(text),
        _ => Err(cx.type_error("Illegal invocation")),
    }
}

fn set_character_data(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let item = character(cx, args)?;
    write_character_data(cx, &item, args.get(0))
}

fn write_character_data(cx: &Context, item: &ChildNode, value: Value) -> JsResult<Value> {
    let value = if value.same_bits(Value::null()) { None } else { Some(cx.to_string(value)?) };
    cx.poll()?;
    let document = item.document.get().borrow().expect("the node traces its document");
    let target = item.node();
    let replace = |units: &[u16]| target.replace_character_data(units, document.character_budget.get());
    let remaining = match value {
        Some(string) => cx.with_str(string, replace)?,
        None => replace(&[]),
    }.map_err(|error| match error {
        web_dom::Error::Limit => cx.range_error("Character data storage limit"),
        web_dom::Error::Unsupported(feature) => cx.unsupported(feature),
    })?;
    document.character_budget.set(remaining);
    Ok(Value::undefined())
}

fn node_value(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    if args.this().downcast::<CharacterData>().is_some() { return character_data(cx, args); }
    receiver(cx, args.this())?;
    Ok(Value::null())
}

fn text_content(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    if args.this().downcast::<Element>().is_none() { return node_value(cx, args); }
    let (document, number) = position(cx, args.this())?;
    let index = index(document);
    let mut text = String::new();
    for i in number + 1..node(&index, number).end() {
        cx.poll()?;
        if let Data::Text(value) = &*node(&index, i).data() { text.push_str(value); }
    }
    cx.string(&text)
}

fn set_text_content(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    if args.this().downcast::<Element>().is_some() { return Err(cx.unsupported("DOM mutation")); }
    set_node_value(cx, args)
}

fn set_node_value(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    if args.this().downcast::<CharacterData>().is_some() {
        let item = character(cx, args)?;
        let value = if nullish(args.get(0)) { Value::null() } else { args.get(0) };
        return write_character_data(cx, &item, value);
    }
    receiver(cx, args.this())?;
    // The nullable DOMString is converted even for node kinds with no value.
    if !nullish(args.get(0)) { cx.to_string(args.get(0))?; }
    Ok(Value::undefined())
}

fn mutate_child(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    receiver(cx, args.this())?;
    receiver(cx, args.get(0))?;
    Err(cx.unsupported("DOM mutation"))
}

enum Mutation { Insert, Replace }

fn mutate_pair(cx: &Context, args: Args<'_>, operation: Mutation) -> JsResult<Value> {
    receiver(cx, args.this())?;
    if args.count() < 2 { return Err(cx.type_error("2 arguments required")); }
    receiver(cx, args.get(0))?;
    if matches!(operation, Mutation::Replace) || !nullish(args.get(1)) { receiver(cx, args.get(1))?; }
    Err(cx.unsupported("DOM mutation"))
}
