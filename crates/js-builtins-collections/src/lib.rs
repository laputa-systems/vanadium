//! Intrinsic tables for collections.

use js_runtime::{
    Attributes, Constructor, Entry, EntryKey, EntryValue, Symbol, constant, constructor, getter,
    unsupported_method,
};

const MAP_STATICS: &[Entry] = &[
    unsupported_method("groupBy", 2, "Map.groupBy"),
    getter("", |_, args| Ok(args.this())).symbol(Symbol::Species),
];

const MAP_PROTOTYPE: &[Entry] = &[
    unsupported_method("get", 1, "Map.prototype.get"),
    unsupported_method("set", 2, "Map.prototype.set"),
    unsupported_method("has", 1, "Map.prototype.has"),
    unsupported_method("delete", 1, "Map.prototype.delete"),
    unsupported_method("clear", 0, "Map.prototype.clear"),
    unsupported_method("entries", 0, "Map.prototype.entries"),
    unsupported_method("forEach", 1, "Map.prototype.forEach"),
    unsupported_method("keys", 0, "Map.prototype.keys"),
    getter("size", |cx, _| Err(cx.unsupported("Map.prototype.size"))),
    unsupported_method("values", 0, "Map.prototype.values"),
    unsupported_method("getOrInsert", 2, "Map.prototype.getOrInsert"),
    unsupported_method("getOrInsertComputed", 2, "Map.prototype.getOrInsertComputed"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("Map"), Attributes::TAG).symbol(Symbol::ToStringTag),
    Entry::new(EntryKey::Name(""), EntryValue::Alias("entries"), Attributes::METHOD).symbol(Symbol::Iterator),
];

pub const MAP: Constructor = constructor("Map", 0, |cx, _| Err(cx.unsupported("Map")),
    MAP_STATICS, MAP_PROTOTYPE);

const SET_STATICS: &[Entry] = &[
    getter("", |_, args| Ok(args.this())).symbol(Symbol::Species),
];

const SET_PROTOTYPE: &[Entry] = &[
    unsupported_method("has", 1, "Set.prototype.has"),
    unsupported_method("add", 1, "Set.prototype.add"),
    unsupported_method("delete", 1, "Set.prototype.delete"),
    unsupported_method("difference", 1, "Set.prototype.difference"),
    unsupported_method("clear", 0, "Set.prototype.clear"),
    unsupported_method("entries", 0, "Set.prototype.entries"),
    unsupported_method("forEach", 1, "Set.prototype.forEach"),
    unsupported_method("intersection", 1, "Set.prototype.intersection"),
    unsupported_method("isSubsetOf", 1, "Set.prototype.isSubsetOf"),
    unsupported_method("isSupersetOf", 1, "Set.prototype.isSupersetOf"),
    unsupported_method("isDisjointFrom", 1, "Set.prototype.isDisjointFrom"),
    getter("size", |cx, _| Err(cx.unsupported("Set.prototype.size"))),
    unsupported_method("symmetricDifference", 1, "Set.prototype.symmetricDifference"),
    unsupported_method("union", 1, "Set.prototype.union"),
    unsupported_method("values", 0, "Set.prototype.values"),
    Entry::new(EntryKey::Name("keys"), EntryValue::Alias("values"), Attributes::METHOD),
    Entry::new(EntryKey::Name(""), EntryValue::Text("Set"), Attributes::TAG).symbol(Symbol::ToStringTag),
    Entry::new(EntryKey::Name(""), EntryValue::Alias("values"), Attributes::METHOD).symbol(Symbol::Iterator),
];

pub const SET: Constructor = constructor("Set", 0, |cx, _| Err(cx.unsupported("Set")),
    SET_STATICS, SET_PROTOTYPE);

const WEAK_MAP_PROTOTYPE: &[Entry] = &[
    unsupported_method("delete", 1, "WeakMap.prototype.delete"),
    unsupported_method("get", 1, "WeakMap.prototype.get"),
    unsupported_method("set", 2, "WeakMap.prototype.set"),
    unsupported_method("has", 1, "WeakMap.prototype.has"),
    unsupported_method("getOrInsert", 2, "WeakMap.prototype.getOrInsert"),
    unsupported_method("getOrInsertComputed", 2, "WeakMap.prototype.getOrInsertComputed"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("WeakMap"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const WEAK_MAP: Constructor = constructor("WeakMap", 0, |cx, _| Err(cx.unsupported("WeakMap")),
    &[], WEAK_MAP_PROTOTYPE);

const WEAK_SET_PROTOTYPE: &[Entry] = &[
    unsupported_method("delete", 1, "WeakSet.prototype.delete"),
    unsupported_method("has", 1, "WeakSet.prototype.has"),
    unsupported_method("add", 1, "WeakSet.prototype.add"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("WeakSet"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const WEAK_SET: Constructor = constructor("WeakSet", 0, |cx, _| Err(cx.unsupported("WeakSet")),
    &[], WEAK_SET_PROTOTYPE);

pub const MAP_ITERATOR: &[Entry] = &[
    unsupported_method("next", 0, "Map Iterator.next"),
    constant(Symbol::ToStringTag, "Map Iterator"),
];

pub const SET_ITERATOR: &[Entry] = &[
    unsupported_method("next", 0, "Set Iterator.next"),
    constant(Symbol::ToStringTag, "Set Iterator"),
];
