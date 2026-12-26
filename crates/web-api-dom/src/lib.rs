//! Read-only bindings for a document's own world. Wrappers trace the same nodes as layout.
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
use web_dom::{Data, Index, Node, Tree};

cell! { struct Document: Object { index: Gc<Index>, element_prototype: Value } }
cell! { struct Element: Object { document: Gc<Document>, number: usize } }

const PROPERTY: Attributes = Attributes { enumerable: true, ..Attributes::TAG };

/// Bind a finished tree to the current realm after installing the standard globals.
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
        accessor("id", Some(|cx, args| read_element(cx, args.this(), |e| cx.string(e.attr("id").unwrap_or("")))),
            Some(element_mutation)).attributes(PROPERTY),
        accessor("textContent", Some(text_content), Some(element_mutation)).attributes(PROPERTY),
        method("getAttribute", 1, get_attribute).attributes(Attributes::ORDINARY),
    ])?;
    let base = cx.object_base(document, None)?;
    let wrapper = cx.heap().try_alloc(Document::new(base, tree.index(), element))?.into();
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

fn get_attribute(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    element_receiver(cx, args.this())?;
    let name = argument(cx, args)?;
    let Ok(mut name) = cx.with_str(name, String::from_utf16)? else { return Ok(Value::null()); };
    name.make_ascii_lowercase();
    read_element(cx, args.this(), |element| {
        element.attr(&name).map_or(Ok(Value::null()), |value| cx.string(value))
    })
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
