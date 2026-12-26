//! Intrinsic tables for iterator.

use js_runtime::*;

const ITERATOR_STATICS: &[Entry] = &[
    unsupported_method("from", 1, "Iterator.from"),
    unsupported_method("concat", 0, "Iterator.concat"),
];

const ITERATOR_PROTOTYPE: &[Entry] = &[
    unsupported_method("reduce", 1, "Iterator.prototype.reduce"),
    unsupported_method("toArray", 0, "Iterator.prototype.toArray"),
    unsupported_method("forEach", 1, "Iterator.prototype.forEach"),
    unsupported_method("some", 1, "Iterator.prototype.some"),
    unsupported_method("every", 1, "Iterator.prototype.every"),
    unsupported_method("find", 1, "Iterator.prototype.find"),
    unsupported_method("map", 1, "Iterator.prototype.map"),
    unsupported_method("filter", 1, "Iterator.prototype.filter"),
    unsupported_method("take", 1, "Iterator.prototype.take"),
    unsupported_method("drop", 1, "Iterator.prototype.drop"),
    unsupported_method("flatMap", 1, "Iterator.prototype.flatMap"),
    unsupported_method("", 0, "Iterator.prototype.Symbol.iterator").symbol(Symbol::Iterator),
    accessor("", Some(|cx, _| Err(cx.unsupported("Iterator.prototype.Symbol.toStringTag"))), Some(|cx, _| Err(cx.unsupported("Iterator.prototype.Symbol.toStringTag")))).symbol(Symbol::ToStringTag),
    unsupported_method("", 0, "Iterator.prototype.Symbol.dispose").symbol(Symbol::Dispose),
];

pub const ITERATOR: Constructor = constructor("Iterator", 0, |cx, _| Err(cx.unsupported("Iterator")),
    ITERATOR_STATICS, ITERATOR_PROTOTYPE);
