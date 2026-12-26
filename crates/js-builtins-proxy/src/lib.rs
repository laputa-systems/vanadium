//! Intrinsic tables for proxy.

use js_runtime::{Attributes, Entry, EntryKey, EntryValue, Symbol, unsupported_method};

pub const PROXY: &[Entry] = &[
    unsupported_method("revocable", 2, "Proxy.revocable"),
];

pub const REFLECT: &[Entry] = &[
    unsupported_method("defineProperty", 3, "Reflect.defineProperty"),
    unsupported_method("deleteProperty", 2, "Reflect.deleteProperty"),
    unsupported_method("apply", 3, "Reflect.apply"),
    unsupported_method("construct", 2, "Reflect.construct"),
    unsupported_method("get", 2, "Reflect.get"),
    unsupported_method("getOwnPropertyDescriptor", 2, "Reflect.getOwnPropertyDescriptor"),
    unsupported_method("getPrototypeOf", 1, "Reflect.getPrototypeOf"),
    unsupported_method("has", 2, "Reflect.has"),
    unsupported_method("isExtensible", 1, "Reflect.isExtensible"),
    unsupported_method("ownKeys", 1, "Reflect.ownKeys"),
    unsupported_method("preventExtensions", 1, "Reflect.preventExtensions"),
    unsupported_method("set", 3, "Reflect.set"),
    unsupported_method("setPrototypeOf", 2, "Reflect.setPrototypeOf"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("Reflect"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const GLOBALS: &[Entry] = &[
    unsupported_method("Proxy", 2, "Proxy"),
];
