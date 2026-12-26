//! Intrinsic tables for array.

use js_runtime::*;

const ARRAY_STATICS: &[Entry] = &[
    unsupported_method("isArray", 1, "Array.isArray"),
    unsupported_method("from", 1, "Array.from"),
    unsupported_method("fromAsync", 1, "Array.fromAsync"),
    unsupported_method("of", 0, "Array.of"),
    getter("", |_, args| Ok(args.this())).symbol(Symbol::Species),
];

const ARRAY_PROTOTYPE: &[Entry] = &[
    unsupported_method("at", 1, "Array.prototype.at"),
    unsupported_method("concat", 1, "Array.prototype.concat"),
    unsupported_method("copyWithin", 2, "Array.prototype.copyWithin"),
    unsupported_method("fill", 1, "Array.prototype.fill"),
    unsupported_method("find", 1, "Array.prototype.find"),
    unsupported_method("findIndex", 1, "Array.prototype.findIndex"),
    unsupported_method("findLast", 1, "Array.prototype.findLast"),
    unsupported_method("findLastIndex", 1, "Array.prototype.findLastIndex"),
    unsupported_method("lastIndexOf", 1, "Array.prototype.lastIndexOf"),
    unsupported_method("pop", 0, "Array.prototype.pop"),
    unsupported_method("push", 1, "Array.prototype.push"),
    unsupported_method("reverse", 0, "Array.prototype.reverse"),
    unsupported_method("shift", 0, "Array.prototype.shift"),
    unsupported_method("unshift", 1, "Array.prototype.unshift"),
    unsupported_method("slice", 2, "Array.prototype.slice"),
    unsupported_method("sort", 1, "Array.prototype.sort"),
    unsupported_method("splice", 2, "Array.prototype.splice"),
    unsupported_method("includes", 1, "Array.prototype.includes"),
    unsupported_method("indexOf", 1, "Array.prototype.indexOf"),
    unsupported_method("join", 1, "Array.prototype.join"),
    unsupported_method("keys", 0, "Array.prototype.keys"),
    unsupported_method("entries", 0, "Array.prototype.entries"),
    unsupported_method("values", 0, "Array.prototype.values"),
    unsupported_method("forEach", 1, "Array.prototype.forEach"),
    unsupported_method("filter", 1, "Array.prototype.filter"),
    unsupported_method("flat", 0, "Array.prototype.flat"),
    unsupported_method("flatMap", 1, "Array.prototype.flatMap"),
    unsupported_method("map", 1, "Array.prototype.map"),
    unsupported_method("every", 1, "Array.prototype.every"),
    unsupported_method("some", 1, "Array.prototype.some"),
    unsupported_method("reduce", 1, "Array.prototype.reduce"),
    unsupported_method("reduceRight", 1, "Array.prototype.reduceRight"),
    unsupported_method("toReversed", 0, "Array.prototype.toReversed"),
    unsupported_method("toSorted", 1, "Array.prototype.toSorted"),
    unsupported_method("toSpliced", 2, "Array.prototype.toSpliced"),
    unsupported_method("with", 2, "Array.prototype.with"),
    unsupported_method("toLocaleString", 0, "Array.prototype.toLocaleString"),
    unsupported_method("toString", 0, "Array.prototype.toString"),
    Entry::new(EntryKey::Name(""), EntryValue::Alias("values"), Attributes::METHOD).symbol(Symbol::Iterator),
    Entry::new(EntryKey::Name(""), EntryValue::Unscopables(&["at", "copyWithin", "entries", "fill", "find", "findIndex", "findLast", "findLastIndex", "flat", "flatMap", "includes", "keys", "toReversed", "toSorted", "toSpliced", "values"]), Attributes::TAG).symbol(Symbol::Unscopables),
];

pub const ARRAY: Constructor = constructor("Array", 1, |cx, _| Err(cx.unsupported("Array")),
    ARRAY_STATICS, ARRAY_PROTOTYPE);
