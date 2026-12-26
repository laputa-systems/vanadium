//! Intrinsic tables for weak-refs.

use js_runtime::{
    Attributes, Constructor, Entry, EntryKey, EntryValue, Symbol, constructor,
    unsupported_method,
};

const WEAK_REF_PROTOTYPE: &[Entry] = &[
    unsupported_method("deref", 0, "WeakRef.prototype.deref"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("WeakRef"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const WEAK_REF: Constructor = constructor("WeakRef", 1, |cx, _| Err(cx.unsupported("WeakRef")),
    &[], WEAK_REF_PROTOTYPE);

const FINALIZATION_REGISTRY_PROTOTYPE: &[Entry] = &[
    unsupported_method("register", 2, "FinalizationRegistry.prototype.register"),
    unsupported_method("unregister", 1, "FinalizationRegistry.prototype.unregister"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("FinalizationRegistry"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const FINALIZATION_REGISTRY: Constructor = constructor("FinalizationRegistry", 1, |cx, _| Err(cx.unsupported("FinalizationRegistry")),
    &[], FINALIZATION_REGISTRY_PROTOTYPE);
