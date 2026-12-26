//! Intrinsic tables for function.

use js_runtime::*;

const FUNCTION_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text(""), Attributes::TAG),
    unsupported_method("apply", 2, "Function.prototype.apply"),
    unsupported_method("bind", 1, "Function.prototype.bind"),
    unsupported_method("call", 1, "Function.prototype.call"),
    unsupported_method("toString", 0, "Function.prototype.toString"),
    accessor("arguments", Some(|cx, _| Err(cx.unsupported("Function.prototype.arguments"))), Some(|cx, _| Err(cx.unsupported("Function.prototype.arguments")))),
    accessor("caller", Some(|cx, _| Err(cx.unsupported("Function.prototype.caller"))), Some(|cx, _| Err(cx.unsupported("Function.prototype.caller")))),
    method("", 1, |cx, args| Ok(Value::bool(cx.ordinary_has_instance(args.this(), args.get(0))?))).symbol(Symbol::HasInstance).attributes(Attributes::CONSTANT),
];

pub const FUNCTION: Constructor = constructor("Function", 1, |cx, _| Err(cx.unsupported("Function")),
    &[], FUNCTION_PROTOTYPE);

pub const GLOBALS: &[Entry] = &[
    unsupported_method("eval", 1, "eval"),
];
