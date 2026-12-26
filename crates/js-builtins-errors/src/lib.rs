//! Intrinsic tables for errors.

use js_runtime::*;

const ERROR_STATICS: &[Entry] = &[
    unsupported_method("captureStackTrace", 2, "Error.captureStackTrace"),
    unsupported_method("isError", 1, "Error.isError"),
    Entry::new(EntryKey::Name("stackTraceLimit"), EntryValue::Number(10.0), Attributes { writable: true, enumerable: true, configurable: true }),
];

const ERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("Error"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
    unsupported_method("toString", 0, "Error.prototype.toString"),
];

pub const ERROR: Constructor = constructor("Error", 1, |cx, _| Err(cx.unsupported("Error")),
    ERROR_STATICS, ERROR_PROTOTYPE);

const EVAL_ERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("EvalError"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
];

pub const EVAL_ERROR: Constructor = constructor("EvalError", 1, |cx, _| Err(cx.unsupported("EvalError")),
    &[], EVAL_ERROR_PROTOTYPE).parent(Intrinsic::Error);

const RANGE_ERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("RangeError"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
];

pub const RANGE_ERROR: Constructor = constructor("RangeError", 1, |cx, _| Err(cx.unsupported("RangeError")),
    &[], RANGE_ERROR_PROTOTYPE).parent(Intrinsic::Error);

const REFERENCE_ERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("ReferenceError"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
];

pub const REFERENCE_ERROR: Constructor = constructor("ReferenceError", 1, |cx, _| Err(cx.unsupported("ReferenceError")),
    &[], REFERENCE_ERROR_PROTOTYPE).parent(Intrinsic::Error);

const SYNTAX_ERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("SyntaxError"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
];

pub const SYNTAX_ERROR: Constructor = constructor("SyntaxError", 1, |cx, _| Err(cx.unsupported("SyntaxError")),
    &[], SYNTAX_ERROR_PROTOTYPE).parent(Intrinsic::Error);

const TYPE_ERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("TypeError"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
];

pub const TYPE_ERROR: Constructor = constructor("TypeError", 1, |cx, _| Err(cx.unsupported("TypeError")),
    &[], TYPE_ERROR_PROTOTYPE).parent(Intrinsic::Error);

const URIERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("URIError"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
];

pub const URIERROR: Constructor = constructor("URIError", 1, |cx, _| Err(cx.unsupported("URIError")),
    &[], URIERROR_PROTOTYPE).parent(Intrinsic::Error);

const AGGREGATE_ERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("AggregateError"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
];

pub const AGGREGATE_ERROR: Constructor = constructor("AggregateError", 2, |cx, _| Err(cx.unsupported("AggregateError")),
    &[], AGGREGATE_ERROR_PROTOTYPE).parent(Intrinsic::Error);
