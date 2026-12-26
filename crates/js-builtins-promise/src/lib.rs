//! Intrinsic tables for promise.

use js_runtime::{
    Attributes, Constructor, Entry, EntryKey, EntryValue, Symbol, constructor, getter,
    unsupported_method,
};

const PROMISE_STATICS: &[Entry] = &[
    unsupported_method("all", 1, "Promise.all"),
    unsupported_method("allSettled", 1, "Promise.allSettled"),
    unsupported_method("any", 1, "Promise.any"),
    unsupported_method("race", 1, "Promise.race"),
    unsupported_method("resolve", 1, "Promise.resolve"),
    unsupported_method("reject", 1, "Promise.reject"),
    unsupported_method("withResolvers", 0, "Promise.withResolvers"),
    unsupported_method("try", 1, "Promise.try"),
    getter("", |_, args| Ok(args.this())).symbol(Symbol::Species),
];

const PROMISE_PROTOTYPE: &[Entry] = &[
    unsupported_method("then", 2, "Promise.prototype.then"),
    unsupported_method("catch", 1, "Promise.prototype.catch"),
    unsupported_method("finally", 1, "Promise.prototype.finally"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("Promise"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const PROMISE: Constructor = constructor("Promise", 1, |cx, _| Err(cx.unsupported("Promise")),
    PROMISE_STATICS, PROMISE_PROTOTYPE);
