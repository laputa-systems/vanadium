use js_engine::{
    Args, Attributes, Context, Descriptor, Function, Gc, Intrinsic, JsError, JsResult, Lease, Object,
    Symbol, Value, cell, constant, getter,
};

cell! { struct DomException: JsError {} }

const HIERARCHY: &str = "HierarchyRequestError";
const NOT_FOUND: &str = "NotFoundError";
const INVALID_CHARACTER: &str = "InvalidCharacterError";
const SYNTAX: &str = "SyntaxError";
const SECURITY: &str = "SecurityError";
const QUOTA: &str = "QuotaExceededError";

// Web IDL §4.4 retains constants even for three retired exception names.
const LEGACY: &[(&str, Option<&str>)] = &[
    ("INDEX_SIZE_ERR", Some("IndexSizeError")),
    ("DOMSTRING_SIZE_ERR", None),
    ("HIERARCHY_REQUEST_ERR", Some(HIERARCHY)),
    ("WRONG_DOCUMENT_ERR", Some("WrongDocumentError")),
    ("INVALID_CHARACTER_ERR", Some(INVALID_CHARACTER)),
    ("NO_DATA_ALLOWED_ERR", None),
    ("NO_MODIFICATION_ALLOWED_ERR", Some("NoModificationAllowedError")),
    ("NOT_FOUND_ERR", Some(NOT_FOUND)),
    ("NOT_SUPPORTED_ERR", Some("NotSupportedError")),
    ("INUSE_ATTRIBUTE_ERR", Some("InUseAttributeError")),
    ("INVALID_STATE_ERR", Some("InvalidStateError")),
    ("SYNTAX_ERR", Some(SYNTAX)),
    ("INVALID_MODIFICATION_ERR", Some("InvalidModificationError")),
    ("NAMESPACE_ERR", Some("NamespaceError")),
    ("INVALID_ACCESS_ERR", Some("InvalidAccessError")),
    ("VALIDATION_ERR", None),
    ("TYPE_MISMATCH_ERR", Some("TypeMismatchError")),
    ("SECURITY_ERR", Some(SECURITY)),
    ("NETWORK_ERR", Some("NetworkError")),
    ("ABORT_ERR", Some("AbortError")),
    ("URL_MISMATCH_ERR", Some("URLMismatchError")),
    ("QUOTA_EXCEEDED_ERR", Some(QUOTA)),
    ("TIMEOUT_ERR", Some("TimeoutError")),
    ("INVALID_NODE_TYPE_ERR", Some("InvalidNodeTypeError")),
    ("DATA_CLONE_ERR", Some("DataCloneError")),
];

fn receiver(cx: &Context, args: Args<'_>) -> JsResult<Lease<DomException>> {
    args.this().downcast::<DomException>().and_then(Gc::borrow).ok_or_else(|| cx.type_error("Illegal invocation"))
}

fn code(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let name = receiver(cx, args)?.base.name.get();
    cx.with_str(name, |units| {
        let entry = LEGACY.iter().position(|(_, label)| label.is_some_and(|s| s.encode_utf16().eq(units.iter().copied())));
        Value::number(entry.map_or(0, |i| i + 1) as f64)
    })
}

fn create(cx: &Context, prototype: Value, message: Value, name: Value) -> JsResult<Value> {
    let base = JsError::new(cx.object_base(prototype, None)?, name, message, Value::undefined());
    Ok(cx.heap().try_alloc(DomException::new(base))?.into())
}

pub(super) fn hierarchy(cx: &Context, prototype: Value) -> JsResult<Value> {
    create(cx, prototype, cx.string("The node cannot be inserted here.")?, cx.string(HIERARCHY)?)
}

pub(super) fn not_found(cx: &Context, prototype: Value) -> JsResult<Value> {
    create(cx, prototype, cx.string("The reference is not a child of this node.")?, cx.string(NOT_FOUND)?)
}

pub(super) fn invalid_character(cx: &Context, prototype: Value) -> JsResult<Value> {
    create(cx, prototype, cx.string("Invalid attribute local name")?, cx.string(INVALID_CHARACTER)?)
}

pub(super) fn syntax(cx: &Context, prototype: Value) -> JsResult<Value> {
    create(cx, prototype, cx.string("Invalid selector")?, cx.string(SYNTAX)?)
}

pub(super) fn security(cx: &Context, prototype: Value) -> JsResult<Value> {
    create(cx, prototype, cx.string("Access to cookies is denied for this document.")?, cx.string(SECURITY)?)
}

fn storage_error(cx: &Context, document: Value, name: &str, message: &str) -> JsResult<Value> {
    let document = super::document_receiver(cx, document)?.borrow().ok_or_else(|| cx.type_error("Illegal invocation"))?;
    create(cx, document.exception_prototype.get(), cx.string(message)?, cx.string(name)?)
}

/// Create a SecurityError for denied storage access in the document's realm.
///
/// # Errors
/// Returns an invalid receiver exception, allocation failure or execution stop.
pub fn storage_denied(cx: &Context, document: Value) -> JsResult<Value> {
    storage_error(cx, document, SECURITY, "Access to local storage is denied for this document.")
}

/// Create a QuotaExceededError for a rejected storage write.
///
/// # Errors
/// Returns an invalid receiver exception, allocation failure or execution stop.
pub fn storage_quota_exceeded(cx: &Context, document: Value) -> JsResult<Value> {
    storage_error(cx, document, QUOTA, "The local storage quota was exceeded.")
}

fn construct(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    if args.new_target().same_bits(Value::undefined()) {
        return Err(cx.type_error("DOMException requires new"));
    }
    let prototype = cx.get(args.new_target(), cx.key("prototype")?)?;
    let prototype = if prototype.downcast::<Object>().is_some() { prototype } else { args.captured(0) };
    let string = |value: Value, default| {
        if value.same_bits(Value::undefined()) { cx.string(default) } else { cx.to_string(value) }
    };
    create(cx, prototype, string(args.get(0), "")?, string(args.get(1), "Error")?)
}

pub(super) fn install(cx: &Context) -> JsResult<Value> {
    let prototype = cx.object_with_prototype(cx.intrinsic(Intrinsic::ErrorPrototype))?;
    let constructor = cx.native_function(construct, &[prototype])?;
    constructor.downcast::<Function>().and_then(Gc::borrow).expect("native function").constructible.set(true);
    cx.name_function(constructor, "DOMException", 0)?;
    let define = |target, key, value, attributes| {
        if !cx.define_property(target, cx.key(key)?, Descriptor::data(value, attributes))? {
            return Err(cx.type_error("Cannot define DOMException property"));
        }
        Ok(())
    };
    define(constructor, "prototype", prototype, Attributes::CONSTANT)?;
    define(prototype, "constructor", constructor, Attributes::METHOD)?;
    cx.install(prototype, &[
        constant(Symbol::ToStringTag, "DOMException"),
        getter("name", |cx, args| Ok(receiver(cx, args)?.base.name.get())).attributes(super::PROPERTY),
        getter("message", |cx, args| Ok(receiver(cx, args)?.base.message.get())).attributes(super::PROPERTY),
        getter("code", code).attributes(super::PROPERTY),
    ])?;
    for (index, &(key, _)) in LEGACY.iter().enumerate() {
        let value = Value::number((index + 1) as f64);
        define(constructor, key, value, Attributes::ENUMERABLE)?;
        define(prototype, key, value, Attributes::ENUMERABLE)?;
    }
    define(cx.global(), "DOMException", constructor, Attributes::METHOD)?;
    Ok(prototype)
}
