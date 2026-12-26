//! Intrinsic tables for errors.

use js_runtime::{
    Args, Attributes, Constructor, Context, Descriptor, Entry, EntryKey, EntryValue, Intrinsic,
    JsError, JsResult, Object, Value, constructor, method,
};

const ERROR_STATICS: &[Entry] = &[
    method("captureStackTrace", 2, |cx, args| (cx.hooks().capture_stack)(cx, args)),
    method("isError", 1, |_, args| Ok(Value::bool(args.get(0).downcast::<JsError>().is_some()))),
    Entry::new(EntryKey::Name("stackTraceLimit"), EntryValue::Number(10.0), Attributes { writable: true, enumerable: true, configurable: true }),
];

const ERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("Error"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
    method("toString", 0, to_string),
];

pub const ERROR: Constructor = constructor("Error", 1, |cx, args| construct(cx, args, Intrinsic::ErrorPrototype, "Error"),
    ERROR_STATICS, ERROR_PROTOTYPE);

const EVAL_ERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("EvalError"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
];

pub const EVAL_ERROR: Constructor = constructor("EvalError", 1, |cx, args| construct(cx, args, Intrinsic::EvalErrorPrototype, "EvalError"),
    &[], EVAL_ERROR_PROTOTYPE).parent(Intrinsic::Error);

const RANGE_ERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("RangeError"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
];

pub const RANGE_ERROR: Constructor = constructor("RangeError", 1, |cx, args| construct(cx, args, Intrinsic::RangeErrorPrototype, "RangeError"),
    &[], RANGE_ERROR_PROTOTYPE).parent(Intrinsic::Error);

const REFERENCE_ERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("ReferenceError"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
];

pub const REFERENCE_ERROR: Constructor = constructor("ReferenceError", 1, |cx, args| construct(cx, args, Intrinsic::ReferenceErrorPrototype, "ReferenceError"),
    &[], REFERENCE_ERROR_PROTOTYPE).parent(Intrinsic::Error);

const SYNTAX_ERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("SyntaxError"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
];

pub const SYNTAX_ERROR: Constructor = constructor("SyntaxError", 1, |cx, args| construct(cx, args, Intrinsic::SyntaxErrorPrototype, "SyntaxError"),
    &[], SYNTAX_ERROR_PROTOTYPE).parent(Intrinsic::Error);

const TYPE_ERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("TypeError"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
];

pub const TYPE_ERROR: Constructor = constructor("TypeError", 1, |cx, args| construct(cx, args, Intrinsic::TypeErrorPrototype, "TypeError"),
    &[], TYPE_ERROR_PROTOTYPE).parent(Intrinsic::Error);

const URIERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("URIError"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
];

pub const URIERROR: Constructor = constructor("URIError", 1, |cx, args| construct(cx, args, Intrinsic::URIErrorPrototype, "URIError"),
    &[], URIERROR_PROTOTYPE).parent(Intrinsic::Error);

const AGGREGATE_ERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("AggregateError"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
];

pub const AGGREGATE_ERROR: Constructor = constructor("AggregateError", 2, |cx, _| Err(cx.unsupported("AggregateError")),
    &[], AGGREGATE_ERROR_PROTOTYPE).parent(Intrinsic::Error);

fn construct(cx: &Context, args: Args<'_>, id: Intrinsic, name: &str) -> JsResult<Value> {
    let target = if args.new_target().same_bits(Value::undefined()) { args.callee() } else { args.new_target() };
    let mut proto = cx.get(target, cx.key("prototype")?)?;
    if proto.downcast::<Object>().is_none() { proto = cx.intrinsic(id); }
    let message = if args.get(0).same_bits(Value::undefined()) { cx.string("")? } else { cx.to_string(args.get(0))? };
    let value = cx.heap().try_alloc(JsError::new(cx.object_base(proto, None)?, cx.string(name)?, message, Value::undefined()))?.into();
    if !args.get(0).same_bits(Value::undefined()) {
        cx.define_property(value, cx.key("message")?, Descriptor::data(message, Attributes::METHOD))?;
    }
    let options = args.get(1);
    if options.downcast::<Object>().is_some() && cx.has(options, cx.key("cause")?)? {
        let key = cx.key("cause")?;
        cx.define_property(value, key, Descriptor::data(cx.get(options, key)?, Attributes::METHOD))?;
    }
    Ok(value)
}

fn to_string(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let value = args.this();
    if value.downcast::<Object>().is_none() { return Err(cx.type_error("Method Error.prototype.toString called on non-object")); }
    let text = |key, fallback| {
        let item = cx.get(value, cx.key(key)?)?;
        if item.same_bits(Value::undefined()) { cx.string(fallback) } else { cx.to_string(item) }
    };
    let name = text("name", "Error")?;
    let message = text("message", "")?;
    if !cx.to_boolean(name) { return Ok(message); }
    if !cx.to_boolean(message) { return Ok(name); }
    cx.concat(cx.concat(name, cx.string(": ")?)?, message)
}
