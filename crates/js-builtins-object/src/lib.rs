//! Intrinsic tables for object.

use js_runtime::*;

const OBJECT_STATICS: &[Entry] = &[
    unsupported_method("assign", 2, "Object.assign"),
    unsupported_method("getOwnPropertyDescriptor", 2, "Object.getOwnPropertyDescriptor"),
    unsupported_method("getOwnPropertyDescriptors", 1, "Object.getOwnPropertyDescriptors"),
    unsupported_method("getOwnPropertyNames", 1, "Object.getOwnPropertyNames"),
    unsupported_method("getOwnPropertySymbols", 1, "Object.getOwnPropertySymbols"),
    unsupported_method("hasOwn", 2, "Object.hasOwn"),
    unsupported_method("is", 2, "Object.is"),
    unsupported_method("preventExtensions", 1, "Object.preventExtensions"),
    unsupported_method("seal", 1, "Object.seal"),
    unsupported_method("create", 2, "Object.create"),
    unsupported_method("defineProperties", 2, "Object.defineProperties"),
    unsupported_method("defineProperty", 3, "Object.defineProperty"),
    unsupported_method("freeze", 1, "Object.freeze"),
    unsupported_method("getPrototypeOf", 1, "Object.getPrototypeOf"),
    unsupported_method("setPrototypeOf", 2, "Object.setPrototypeOf"),
    unsupported_method("isExtensible", 1, "Object.isExtensible"),
    unsupported_method("isFrozen", 1, "Object.isFrozen"),
    unsupported_method("isSealed", 1, "Object.isSealed"),
    unsupported_method("keys", 1, "Object.keys"),
    unsupported_method("entries", 1, "Object.entries"),
    unsupported_method("fromEntries", 1, "Object.fromEntries"),
    unsupported_method("values", 1, "Object.values"),
    unsupported_method("groupBy", 2, "Object.groupBy"),
];

const OBJECT_PROTOTYPE: &[Entry] = &[
    unsupported_method("__defineGetter__", 2, "Object.prototype.__defineGetter__"),
    unsupported_method("__defineSetter__", 2, "Object.prototype.__defineSetter__"),
    unsupported_method("hasOwnProperty", 1, "Object.prototype.hasOwnProperty"),
    unsupported_method("__lookupGetter__", 1, "Object.prototype.__lookupGetter__"),
    unsupported_method("__lookupSetter__", 1, "Object.prototype.__lookupSetter__"),
    unsupported_method("isPrototypeOf", 1, "Object.prototype.isPrototypeOf"),
    unsupported_method("propertyIsEnumerable", 1, "Object.prototype.propertyIsEnumerable"),
    unsupported_method("toString", 0, "Object.prototype.toString"),
    unsupported_method("valueOf", 0, "Object.prototype.valueOf"),
    accessor("__proto__", Some(|cx, _| Err(cx.unsupported("Object.prototype.__proto__"))), Some(|cx, _| Err(cx.unsupported("Object.prototype.__proto__")))),
    unsupported_method("toLocaleString", 0, "Object.prototype.toLocaleString"),
];

pub const OBJECT: Constructor = constructor("Object", 1, |cx, _| Err(cx.unsupported("Object")),
    OBJECT_STATICS, OBJECT_PROTOTYPE);
