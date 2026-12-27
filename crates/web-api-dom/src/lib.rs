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
    Args, Attributes, Context, Descriptor, Gc, JsResult, Lease, Object, Shared, Symbol, Value,
    accessor, cell, constant, getter, method,
};
use web_css::{SelectorError, SelectorQuery};
use web_dom::{ATTRIBUTE_BUDGET, CHARACTER_DATA_BUDGET, Data, Index, MAX_ATTRIBUTE_NAME, Node, Tree};

mod cookie;
mod events;
mod exception;
mod lists;
mod location;
mod move_child;
mod nodes;

#[doc(inline)]
pub use cookie::{CookieAccess, CookieError, CookieHooks};
#[doc(inline)]
pub use exception::{storage_denied, storage_quota_exceeded};
#[doc(inline)]
pub use events::{MouseInput, MouseKind, WheelInput, complete, dispatch_mouse, dispatch_mouse_at,
    dispatch_scroll, dispatch_wheel, listener_count, new_window};

cell! { struct EventTarget: Object { first: Option<Gc<events::Listener>> } }
cell! { struct Document: EventTarget {
    index: Gc<Index>, element_prototype: Value, text_prototype: Value, comment_prototype: Value,
    doctype_prototype: Value, list_prototype: Value, child_nodes: Value,
    exception_prototype: Value, attribute_budget: usize, character_budget: usize,
    event_prototype: Value, mouse_prototype: Value, wheel_prototype: Value, readiness: Shared<events::ReadyState>,
    window: Option<Gc<events::Window>>, cookies: Option<Shared<CookieAccess>>, location: Option<Gc<location::Location>>
} }
cell! { struct ChildNode: EventTarget { document: Gc<Document>, handle: Gc<Node>, child_nodes: Value } }
cell! { struct Element: ChildNode {} }
cell! { struct CharacterData: ChildNode {} }
cell! { struct DocumentType: ChildNode {} }

const PROPERTY: Attributes = Attributes { enumerable: true, ..Attributes::TAG };

/// Bind a tree to the current realm after installing the standard globals.
///
/// # Errors
/// Returns allocation and property definition failures. Additional worlds
/// for an already-bound document are unsupported.
pub fn install(cx: &Context, tree: &Tree<'_>) -> JsResult<()> {
    install_with_cookies(cx, tree, None)
}

/// Bind a tree and its optional document-local cookie hooks to the current realm.
///
/// Use a fresh [`CookieAccess`] for each document. Without hooks, cookie
/// operations report an unsupported feature.
///
/// # Errors
/// Returns the same initialization errors as [`install`].
pub fn install_with_cookies(cx: &Context, tree: &Tree<'_>, cookies: Option<Shared<CookieAccess>>) -> JsResult<()> {
    install_with_address(cx, tree, cookies, None)
}

/// Bind a document with optional cookie hooks and a committed URL.
///
/// The embedder supplies bounded, serialized address text for display only.
/// The realm copies it during installation. Without an address the getters
/// report an unsupported feature.
///
/// # Errors
/// Returns the same initialization errors as [`install`].
pub fn install_with_address(cx: &Context, tree: &Tree<'_>, cookies: Option<Shared<CookieAccess>>,
    address: Option<&str>) -> JsResult<()> {
    let root = tree.node(0).expect("every tree owns a document node");
    if !root.wrapper().same_bits(Value::undefined()) {
        return Err(cx.unsupported("multiple worlds for one document"));
    }
    let exception = exception::install(cx)?;
    let interfaces = nodes::install(cx, exception)?;
    let document = interfaces.document;
    cx.install(document, &[
        constant(Symbol::ToStringTag, "HTMLDocument"),
        accessor("title", Some(title), Some(document_mutation)).attributes(PROPERTY),
        accessor("cookie", Some(cookie::read), Some(cookie::write)).attributes(PROPERTY),
        getter("URL", location::url).attributes(PROPERTY),
        getter("documentURI", location::url).attributes(PROPERTY),
        getter("readyState", events::ready_state).attributes(PROPERTY),
        getter("documentElement", |cx, args| find_tag(cx, args, "html")).attributes(PROPERTY),
        getter("head", |cx, args| find_tag(cx, args, "head")).attributes(PROPERTY),
        getter("firstElementChild", |cx, args| document_child(cx, args, Child::First)).attributes(PROPERTY),
        getter("lastElementChild", |cx, args| document_child(cx, args, Child::Last)).attributes(PROPERTY),
        getter("childElementCount", |cx, args| document_child(cx, args, Child::Count)).attributes(PROPERTY),
        accessor("body", Some(|cx, args| find_tag(cx, args, "body")), Some(document_mutation)).attributes(PROPERTY),
        getter("doctype", nodes::doctype).attributes(PROPERTY),
        method("getElementById", 1, get_by_id).attributes(Attributes::ORDINARY),
        method("querySelector", 1, |cx, args| {
            query(cx, args, document_receiver(cx, args.this())?, None, Query::First)
        }).attributes(Attributes::ORDINARY),
        method("querySelectorAll", 1, |cx, args| {
            query(cx, args, document_receiver(cx, args.this())?, None, Query::All)
        }).attributes(Attributes::ORDINARY),
    ])?;
    let element = interfaces.element;
    cx.install(element, &[
        constant(Symbol::ToStringTag, "Element"),
        getter("firstElementChild", |cx, args| element_child(cx, args, Child::First)).attributes(PROPERTY),
        getter("lastElementChild", |cx, args| element_child(cx, args, Child::Last)).attributes(PROPERTY),
        getter("childElementCount", |cx, args| element_child(cx, args, Child::Count)).attributes(PROPERTY),
        getter("previousElementSibling", |cx, args| sibling(cx, args, Child::Before)).attributes(PROPERTY),
        getter("nextElementSibling", |cx, args| sibling(cx, args, Child::After)).attributes(PROPERTY),
        getter("tagName", |cx, args| read_element(cx, args.this(), |e| cx.string(&e.tag.to_ascii_uppercase()))).attributes(PROPERTY),
        accessor("id", Some(|cx, args| reflected(cx, args, "id")),
            Some(|cx, args| set_reflected(cx, args, "id"))).attributes(PROPERTY),
        accessor("className", Some(|cx, args| reflected(cx, args, "class")),
            Some(|cx, args| set_reflected(cx, args, "class"))).attributes(PROPERTY),
        method("getAttribute", 1, get_attribute).attributes(Attributes::ORDINARY),
        method("hasAttribute", 1, has_attribute).attributes(Attributes::ORDINARY),
        method("setAttribute", 2, set_attribute).attributes(Attributes::ORDINARY),
        method("removeAttribute", 1, remove_attribute).attributes(Attributes::ORDINARY),
        method("querySelector", 1, |cx, args| element_query(cx, args, Query::First)).attributes(Attributes::ORDINARY),
        method("querySelectorAll", 1, |cx, args| element_query(cx, args, Query::All)).attributes(Attributes::ORDINARY),
        method("matches", 1, |cx, args| element_query(cx, args, Query::Matches)).attributes(Attributes::ORDINARY),
        method("closest", 1, |cx, args| element_query(cx, args, Query::Closest)).attributes(Attributes::ORDINARY),
    ])?;
    let base = EventTarget::new(cx.object_base(document, None)?, None);
    let wrapper = cx.heap().try_alloc(Document::new(base, tree.index(), element, interfaces.text,
        interfaces.comment, interfaces.doctype, interfaces.list, Value::undefined(), exception,
        ATTRIBUTE_BUDGET, CHARACTER_DATA_BUDGET,
        interfaces.event, interfaces.mouse, interfaces.wheel, Shared::new(events::ReadyState::Loading), cx.global().downcast(),
        cookies, address.map(|url| location::create(cx, url)).transpose()?))?.into();
    location::install(cx, wrapper)?;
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

fn document_receiver(cx: &Context, receiver: Value) -> JsResult<Gc<Document>> {
    receiver.downcast::<Document>().ok_or_else(|| cx.type_error("Illegal invocation"))
}

fn element_receiver(cx: &Context, receiver: Value) -> JsResult<Lease<ChildNode>> {
    receiver.downcast::<Element>().map(Gc::upcast).and_then(Gc::borrow).ok_or_else(|| cx.type_error("Illegal invocation"))
}

fn index(document: Gc<Document>) -> Lease<Index> {
    document.borrow().and_then(|d| d.index.get().borrow()).expect("the document traces its index")
}

fn node(index: &Index, number: usize) -> Lease<Node> {
    index.node(number).expect("the leased index traces every node in the tree")
}

impl ChildNode {
    fn node(&self) -> Lease<Node> {
        self.handle.get().borrow().expect("the child wrapper traces its node")
    }

    fn position(&self, cx: &Context) -> JsResult<usize> {
        index(self.document.get()).position(&self.node()).map_err(|_| cx.range_error("Invalid DOM position"))
    }
}

fn read_element<T>(cx: &Context, receiver: Value, read: impl FnOnce(&web_dom::Element) -> JsResult<T>) -> JsResult<T> {
    let element = element_receiver(cx, receiver)?;
    let data = element.node().data();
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
    let handle = index(document).handle(number).map_err(|_| cx.range_error("Invalid DOM position"))?;
    wrap_handle(cx, document, handle)
}

fn wrap_handle(cx: &Context, document: Gc<Document>, handle: Gc<Node>) -> JsResult<Value> {
    let node = handle.borrow().ok_or_else(|| cx.range_error("Invalid DOM node"))?;
    let existing = node.wrapper();
    if !existing.same_bits(Value::undefined()) { return Ok(existing); }
    let owner = document.borrow().expect("the window traces its document");
    let child = |prototype| -> JsResult<_> {
        Ok(ChildNode::new(EventTarget::new(cx.object_base(prototype, None)?, None), document, handle, Value::undefined()))
    };
    let wrapper = match &*node.data() {
        Data::Document => document.into(),
        Data::Element(_) => cx.heap().try_alloc(Element::new(child(owner.element_prototype.get())?))?.into(),
        Data::Doctype => cx.heap().try_alloc(DocumentType::new(child(owner.doctype_prototype.get())?))?.into(),
        Data::Text(_) => cx.heap().try_alloc(CharacterData::new(child(owner.text_prototype.get())?))?.into(),
        Data::Comment(_) => cx.heap().try_alloc(CharacterData::new(child(owner.comment_prototype.get())?))?.into(),
    };
    node.set_wrapper(wrapper);
    Ok(wrapper)
}

fn find_tag(cx: &Context, args: Args<'_>, tag: &str) -> JsResult<Value> {
    let document = document_receiver(cx, args.this())?;
    wrap(cx, document, find(cx, document, |element| element.tag == tag)?)
}

fn element_sibling(cx: &Context, item: &ChildNode, query: fn(usize) -> Child) -> JsResult<Value> {
    let number = item.position(cx)?;
    let parent = item.node().parent().filter(|&parent| parent < number)
        .ok_or_else(|| cx.range_error("Invalid DOM parent"))?;
    child(cx, item.document.get(), parent, query(number))
}

enum Child { First, Last, Count, Before(usize), After(usize) }

fn document_child(cx: &Context, args: Args<'_>, query: Child) -> JsResult<Value> {
    child(cx, document_receiver(cx, args.this())?, 0, query)
}

fn element_child(cx: &Context, args: Args<'_>, query: Child) -> JsResult<Value> {
    let element = element_receiver(cx, args.this())?;
    child(cx, element.document.get(), element.position(cx)?, query)
}

fn sibling(cx: &Context, args: Args<'_>, query: fn(usize) -> Child) -> JsResult<Value> {
    let element = element_receiver(cx, args.this())?;
    element_sibling(cx, &element, query)
}

fn child(cx: &Context, document: Gc<Document>, parent: usize, query: Child) -> JsResult<Value> {
    let index = index(document);
    let invalid = |_| cx.range_error("Invalid DOM child");
    let mut count = 0usize;
    let mut found = None;
    for entry in index.children(parent).map_err(invalid)? {
        cx.poll()?;
        let (number, node) = entry.map_err(invalid)?;
        if !matches!(&*node.data(), Data::Element(_)) { continue; }
        match query {
            Child::Count => count += 1,
            Child::First => return wrap(cx, document, Some(number)),
            Child::Last => found = Some(number),
            Child::Before(target) if number >= target => break,
            Child::Before(_) => found = Some(number),
            Child::After(target) if number > target => return wrap(cx, document, Some(number)),
            Child::After(_) => {}
        }
    }
    if matches!(query, Child::Count) { return Ok(Value::number(count as f64)); }
    wrap(cx, document, found)
}

fn argument(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    if args.count() == 0 { return Err(cx.type_error("1 argument required, but only 0 present")); }
    cx.to_string(args.get(0))
}

enum Query { First, All, Matches, Closest }

fn element_query(cx: &Context, args: Args<'_>, operation: Query) -> JsResult<Value> {
    let element = element_receiver(cx, args.this())?;
    query(cx, args, element.document.get(), Some(&element), operation)
}

fn query(cx: &Context, args: Args<'_>, document: Gc<Document>, scope: Option<&ChildNode>, operation: Query) -> JsResult<Value> {
    let text = argument(cx, args)?;
    let scope = scope.map_or(Ok(0), |element| element.position(cx))?;
    let index = index(document);
    let error = |e| match e {
        web_dom::Error::Limit => cx.range_error("Selector query limit"),
        web_dom::Error::Unsupported(feature) => cx.unsupported(feature),
    };
    let parsed = cx.with_str(text, |units| {
        if units.len() > SelectorQuery::MAX_BYTES { return Err(web_dom::Error::Limit.into()); }
        let source = String::from_utf16(units).map_err(|_| web_dom::Error::Unsupported("unpaired surrogate in selector"))?;
        SelectorQuery::parse(&index, scope, &source)
    })?;
    cx.poll()?;
    let mut selectors = match parsed {
        Ok(selectors) => selectors,
        Err(SelectorError::Failed(cause)) => return Err(error(cause)),
        Err(SelectorError::Invalid) => {
            let document = document.borrow().expect("the query receiver traces its document");
            let exception = exception::syntax(cx, document.exception_prototype.get())?;
            return Err(cx.throw(exception));
        }
    };
    let mut matches = |number| {
        cx.poll()?;
        selectors.matches(number).map_err(error)
    };
    match operation {
        Query::Matches => return Ok(Value::bool(matches(scope)?)),
        Query::First | Query::All => {
            let all = matches!(operation, Query::All).then(|| cx.heap().list_of());
            let end = index.node(scope).map_err(error)?.end();
            if end <= scope || end > index.count() { return Err(error(web_dom::Error::Limit)); }
            for number in scope + 1..end {
                if !matches(number)? { continue; }
                let Some(handles) = all else { return wrap(cx, document, Some(number)); };
                handles.push(cx.heap(), index.handle(number).map_err(error)?)?;
            }
            if let Some(handles) = all { return lists::snapshot(cx, document, handles); }
        }
        Query::Closest => {
            let mut number = scope;
            while number != 0 {
                if matches(number)? { return wrap(cx, document, Some(number)); }
                number = index.node(number).map_err(error)?.parent().filter(|&p| p < number)
                    .ok_or_else(|| error(web_dom::Error::Limit))?;
            }
        }
    }
    Ok(Value::null())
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
        normalized_name(units)
    })
}

fn normalized_name(units: &[u16]) -> Option<String> {
    let mut name = String::from_utf16(units).ok()?;
    name.make_ascii_lowercase();
    Some(name)
}

fn checked_name(cx: &Context, units: &[u16]) -> JsResult<Option<String>> {
    let mut rest = units;
    while rest.len() > 4096 {
        cx.poll()?;
        let (chunk, tail) = rest.split_at(4096);
        if !web_dom::valid_attribute_local_name(chunk.iter().copied()) { return Ok(None); }
        rest = tail;
    }
    if !web_dom::valid_attribute_local_name(rest.iter().copied()) { return Ok(None); }
    if units.len() > MAX_ATTRIBUTE_NAME { return Err(cx.range_error("Attribute name limit")); }
    normalized_name(units).map(Some).ok_or_else(|| cx.unsupported("unpaired surrogate in HTML attribute name"))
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

fn update(cx: &Context, element: &ChildNode, name: &str, value: Option<Value>) -> JsResult<Value> {
    let value = value.map(|v| attribute_value(cx, v)).transpose()?;
    cx.poll()?;
    let document = element.document.get().borrow().expect("the element traces its document");
    let target = element.node();
    let index = index(element.document.get());
    let remaining = index.update_attribute(&target, name, value.as_deref(), document.attribute_budget.get())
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
    let Some(name) = cx.with_str(name, |units| checked_name(cx, units))?? else {
        let document = element.document.get().borrow().expect("the element traces its document");
        let error = exception::invalid_character(cx, document.exception_prototype.get())?;
        return Err(cx.throw(error));
    };
    update(cx, &element, &name, Some(value))
}

fn remove_attribute(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let element = element_receiver(cx, args.this())?;
    let Some(name) = attribute_name(cx, argument(cx, args)?)? else { return Ok(Value::undefined()); };
    update(cx, &element, &name, None)
}

fn title(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let document = document_receiver(cx, args.this())?;
    cx.poll()?;
    let title = index(document).title().map_err(|_| cx.range_error("Document title limit"))?;
    cx.string(&title)
}
