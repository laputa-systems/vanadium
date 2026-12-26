//! Live bindings for a document's own world. Wrappers trace the same nodes as layout.
//!
//! ```
//! # fn bind(cx: &js_engine::Context, tree: &web_dom::Tree<'_>) -> js_engine::JsResult<()> {
//! js_engine::initialize_standard(cx)?;
//! web_api_dom::install(cx, tree)?;
//! let document = cx.get(cx.global(), cx.key("document")?)?;
//! assert!(cx.is_callable(cx.get(document, cx.key("getElementById")?)?));
//! # Ok(())
//! # }
//! ```

use js_engine::{
    Args, Attributes, Context, Descriptor, Gc, JsResult, Lease, Object, Symbol, Value,
    accessor, cell, constant, getter, method,
};
use web_dom::{ATTRIBUTE_BUDGET, Data, Index, MAX_ATTRIBUTE_NAME, Node, Tree};

cell! { struct Document: Object { index: Gc<Index>, element_prototype: Value, attribute_budget: usize } }
cell! { struct Element: Object { document: Gc<Document>, number: usize } }

const PROPERTY: Attributes = Attributes { enumerable: true, ..Attributes::TAG };

/// Bind a tree to the current realm after installing the standard globals.
///
/// # Errors
/// Returns allocation and property definition failures. Additional worlds
/// for an already-bound document are unsupported.
pub fn install(cx: &Context, tree: &Tree<'_>) -> JsResult<()> {
    let root = tree.node(0).expect("every tree owns a document node");
    if !root.wrapper().same_bits(Value::undefined()) {
        return Err(cx.unsupported("multiple worlds for one document"));
    }
    let document = cx.object()?;
    cx.install(document, &[
        constant(Symbol::ToStringTag, "HTMLDocument"),
        accessor("title", Some(title), Some(document_mutation)).attributes(PROPERTY),
        getter("documentElement", |cx, args| find_tag(cx, args, "html")).attributes(PROPERTY),
        accessor("body", Some(|cx, args| find_tag(cx, args, "body")), Some(document_mutation)).attributes(PROPERTY),
        getter("textContent", |cx, args| {
            document_receiver(cx, args.this())?;
            Ok(Value::null())
        }).attributes(PROPERTY),
        method("getElementById", 1, get_by_id).attributes(Attributes::ORDINARY),
    ])?;
    let element = cx.object()?;
    cx.install(element, &[
        constant(Symbol::ToStringTag, "Element"),
        getter("tagName", |cx, args| read_element(cx, args.this(), |e| cx.string(&e.tag.to_ascii_uppercase()))).attributes(PROPERTY),
        accessor("id", Some(|cx, args| reflected(cx, args, "id")),
            Some(|cx, args| set_reflected(cx, args, "id"))).attributes(PROPERTY),
        accessor("className", Some(|cx, args| reflected(cx, args, "class")),
            Some(|cx, args| set_reflected(cx, args, "class"))).attributes(PROPERTY),
        accessor("textContent", Some(text_content), Some(element_mutation)).attributes(PROPERTY),
        method("getAttribute", 1, get_attribute).attributes(Attributes::ORDINARY),
        method("hasAttribute", 1, has_attribute).attributes(Attributes::ORDINARY),
        method("setAttribute", 2, set_attribute).attributes(Attributes::ORDINARY),
        method("removeAttribute", 1, remove_attribute).attributes(Attributes::ORDINARY),
    ])?;
    let base = cx.object_base(document, None)?;
    let wrapper = cx.heap().try_alloc(Document::new(base, tree.index(), element, ATTRIBUTE_BUDGET))?.into();
    if !cx.define_property(cx.global(), cx.key("document")?, Descriptor::data(wrapper, Attributes::ENUMERABLE))? {
        return Err(cx.type_error("Cannot redefine property: document"));
    }
    root.set_wrapper(wrapper);
    Ok(())
}

fn document_mutation(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    document_receiver(cx, args.this())?;
    Err(cx.unsupported("DOM mutation"))
}

fn element_mutation(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    element_receiver(cx, args.this())?;
    Err(cx.unsupported("DOM mutation"))
}

fn document_receiver(cx: &Context, receiver: Value) -> JsResult<Gc<Document>> {
    receiver.downcast::<Document>().ok_or_else(|| cx.type_error("Illegal invocation"))
}

fn element_receiver(cx: &Context, receiver: Value) -> JsResult<Lease<Element>> {
    receiver.downcast::<Element>().and_then(Gc::borrow).ok_or_else(|| cx.type_error("Illegal invocation"))
}

fn index(document: Gc<Document>) -> Lease<Index> {
    document.borrow().and_then(|d| d.index.get().borrow()).expect("the document traces its index")
}

fn node(index: &Index, number: usize) -> Lease<Node> {
    index.handle(number).expect("the index contains every node in the finished tree")
        .borrow().expect("the leased index traces its nodes")
}

fn read_element(cx: &Context, receiver: Value, read: impl FnOnce(&web_dom::Element) -> JsResult<Value>) -> JsResult<Value> {
    let element = element_receiver(cx, receiver)?;
    let data = node(&index(element.document.get()), element.number.get()).data();
    let Data::Element(item) = &*data else { return Err(cx.type_error("Illegal invocation")); };
    read(item)
}

fn find(cx: &Context, document: Gc<Document>, matches: impl Fn(&web_dom::Element) -> bool) -> JsResult<Option<usize>> {
    let index = index(document);
    for i in 1..index.count() {
        cx.poll()?;
        if let Data::Element(element) = &*node(&index, i).data() && matches(element) {
            return Ok(Some(i));
        }
    }
    Ok(None)
}

fn wrap(cx: &Context, document: Gc<Document>, number: Option<usize>) -> JsResult<Value> {
    let Some(number) = number else { return Ok(Value::null()); };
    let node = node(&index(document), number);
    let existing = node.wrapper();
    if !existing.same_bits(Value::undefined()) { return Ok(existing); }
    let prototype = document.borrow().expect("the window traces its document").element_prototype.get();
    let wrapper = cx.heap().try_alloc(Element::new(cx.object_base(prototype, None)?, document, number))?.into();
    node.set_wrapper(wrapper);
    Ok(wrapper)
}

fn find_tag(cx: &Context, args: Args<'_>, tag: &str) -> JsResult<Value> {
    let document = document_receiver(cx, args.this())?;
    wrap(cx, document, find(cx, document, |element| element.tag == tag)?)
}

fn argument(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    if args.count() == 0 { return Err(cx.type_error("1 argument required, but only 0 present")); }
    cx.to_string(args.get(0))
}

fn get_by_id(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let document = document_receiver(cx, args.this())?;
    let id = argument(cx, args)?;
    let number = cx.with_str(id, |units| {
        if units.is_empty() { return Ok(None); }
        find(cx, document, |element| {
            element.attr("id").is_some_and(|id| id.encode_utf16().eq(units.iter().copied()))
        })
    })??;
    wrap(cx, document, number)
}

fn attribute_name(cx: &Context, name: Value) -> JsResult<Option<String>> {
    cx.with_str(name, |units| {
        if units.len() > MAX_ATTRIBUTE_NAME { return None; }
        let mut name = String::from_utf16(units).ok()?;
        name.make_ascii_lowercase();
        Some(name)
    })
}

fn reflected(cx: &Context, args: Args<'_>, name: &str) -> JsResult<Value> {
    read_element(cx, args.this(), |element| cx.string(element.attr(name).unwrap_or("")))
}

fn get_attribute(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    element_receiver(cx, args.this())?;
    let Some(name) = attribute_name(cx, argument(cx, args)?)? else { return Ok(Value::null()); };
    read_element(cx, args.this(), |e| e.attr(&name).map_or(Ok(Value::null()), |value| cx.string(value)))
}

fn has_attribute(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    element_receiver(cx, args.this())?;
    let Some(name) = attribute_name(cx, argument(cx, args)?)? else { return Ok(Value::bool(false)); };
    read_element(cx, args.this(), |e| Ok(Value::bool(e.attr(&name).is_some())))
}

fn attribute_value(cx: &Context, value: Value) -> JsResult<String> {
    cx.with_str(value, |units| {
        if units.len() > ATTRIBUTE_BUDGET { return Err(cx.range_error("Attribute size limit")); }
        String::from_utf16(units).map_err(|_| cx.unsupported("unpaired surrogate in HTML attribute"))
    })?
}

fn update(cx: &Context, element: &Element, name: &str, value: Option<Value>) -> JsResult<Value> {
    let value = value.map(|v| attribute_value(cx, v)).transpose()?;
    cx.poll()?;
    let document = element.document.get().borrow().expect("the element traces its document");
    let target = node(&index(element.document.get()), element.number.get());
    let remaining = target.update_attribute(name, value.as_deref(), document.attribute_budget.get())
        .map_err(|error| match error {
            web_dom::Error::Limit => cx.range_error("Attribute storage limit"),
            web_dom::Error::Unsupported(feature) => cx.unsupported(feature),
        })?;
    document.attribute_budget.set(remaining);
    Ok(Value::undefined())
}

fn set_reflected(cx: &Context, args: Args<'_>, name: &str) -> JsResult<Value> {
    let element = element_receiver(cx, args.this())?;
    update(cx, &element, name, Some(cx.to_string(args.get(0))?))
}

fn set_attribute(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let element = element_receiver(cx, args.this())?;
    if args.count() < 2 {
        return Err(cx.type_error(&format!("2 arguments required, but only {} present", args.count())));
    }
    let name = cx.to_string(args.get(0))?;
    let value = cx.to_string(args.get(1))?;
    let Some(name) = attribute_name(cx, name)? else { return Err(cx.unsupported("HTML attribute name")); };
    update(cx, &element, &name, Some(value))
}

fn remove_attribute(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let element = element_receiver(cx, args.this())?;
    let Some(name) = attribute_name(cx, argument(cx, args)?)? else { return Ok(Value::undefined()); };
    update(cx, &element, &name, None)
}

fn text_content(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let element = element_receiver(cx, args.this())?;
    let index = index(element.document.get());
    let number = element.number.get();
    let mut text = String::new();
    for i in number + 1..node(&index, number).end() {
        cx.poll()?;
        if let Data::Text(value) = &*node(&index, i).data() { text.push_str(value); }
    }
    cx.string(&text)
}

fn title(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let document = document_receiver(cx, args.this())?;
    let Some(number) = find(cx, document, |e| e.tag == "title")? else { return cx.string(""); };
    let index = index(document);
    let mut title = String::new();
    let mut space = false;
    for i in number + 1..node(&index, number).end() {
        cx.poll()?;
        let child = node(&index, i);
        if child.parent() != Some(number) { continue; }
        if let Data::Text(value) = &*child.data() {
            for ch in value.chars() {
                cx.poll()?;
                if ch.is_ascii_whitespace() { space = !title.is_empty(); continue; }
                if space { title.push(' '); space = false; }
                title.push(ch);
            }
        }
    }
    cx.string(&title)
}
