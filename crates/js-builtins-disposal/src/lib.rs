//! Intrinsic tables for disposal.

use js_runtime::{
    Attributes, Constructor, Entry, EntryKey, EntryValue, Intrinsic, Symbol, constructor, getter,
    unsupported_method,
};

const DISPOSABLE_STACK_PROTOTYPE: &[Entry] = &[
    unsupported_method("use", 1, "DisposableStack.prototype.use"),
    unsupported_method("dispose", 0, "DisposableStack.prototype.dispose"),
    unsupported_method("adopt", 2, "DisposableStack.prototype.adopt"),
    unsupported_method("defer", 1, "DisposableStack.prototype.defer"),
    unsupported_method("move", 0, "DisposableStack.prototype.move"),
    getter("disposed", |cx, _| Err(cx.unsupported("DisposableStack.prototype.disposed"))),
    Entry::new(EntryKey::Name(""), EntryValue::Alias("dispose"), Attributes::METHOD).symbol(Symbol::Dispose),
    Entry::new(EntryKey::Name(""), EntryValue::Text("DisposableStack"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const DISPOSABLE_STACK: Constructor = constructor("DisposableStack", 0, |cx, _| Err(cx.unsupported("DisposableStack")),
    &[], DISPOSABLE_STACK_PROTOTYPE);

const ASYNC_DISPOSABLE_STACK_PROTOTYPE: &[Entry] = &[
    unsupported_method("use", 1, "AsyncDisposableStack.prototype.use"),
    unsupported_method("disposeAsync", 0, "AsyncDisposableStack.prototype.disposeAsync"),
    unsupported_method("adopt", 2, "AsyncDisposableStack.prototype.adopt"),
    unsupported_method("defer", 1, "AsyncDisposableStack.prototype.defer"),
    unsupported_method("move", 0, "AsyncDisposableStack.prototype.move"),
    getter("disposed", |cx, _| Err(cx.unsupported("AsyncDisposableStack.prototype.disposed"))),
    Entry::new(EntryKey::Name(""), EntryValue::Alias("disposeAsync"), Attributes::METHOD).symbol(Symbol::AsyncDispose),
    Entry::new(EntryKey::Name(""), EntryValue::Text("AsyncDisposableStack"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const ASYNC_DISPOSABLE_STACK: Constructor = constructor("AsyncDisposableStack", 0, |cx, _| Err(cx.unsupported("AsyncDisposableStack")),
    &[], ASYNC_DISPOSABLE_STACK_PROTOTYPE);

const SUPPRESSED_ERROR_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("name"), EntryValue::Text("SuppressedError"), Attributes::METHOD),
    Entry::new(EntryKey::Name("message"), EntryValue::Text(""), Attributes::METHOD),
];

pub const SUPPRESSED_ERROR: Constructor = constructor("SuppressedError", 3, |cx, _| Err(cx.unsupported("SuppressedError")),
    &[], SUPPRESSED_ERROR_PROTOTYPE).parent(Intrinsic::Error);
