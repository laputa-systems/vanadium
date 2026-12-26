//! Intrinsic tables for typed-array.

use js_runtime::{
    Attributes, Constructor, Entry, EntryKey, EntryValue, Intrinsic, Symbol, constant, constructor,
    getter, unsupported_method,
};

/// Atomics.pause is available independently of shared memory.
pub const ATOMICS: &[Entry] = &[
    constant(Symbol::ToStringTag, "Atomics"),
    unsupported_method("pause", 0, "Atomics.pause"),
];

const TYPED_ARRAY_STATICS: &[Entry] = &[
    unsupported_method("of", 0, "TypedArray.of"),
    unsupported_method("from", 1, "TypedArray.from"),
    getter("", |_, args| Ok(args.this())).symbol(Symbol::Species),
];

const TYPED_ARRAY_PROTOTYPE: &[Entry] = &[
    getter("buffer", |cx, _| Err(cx.unsupported("TypedArray.prototype.buffer"))),
    getter("byteLength", |cx, _| Err(cx.unsupported("TypedArray.prototype.byteLength"))),
    getter("byteOffset", |cx, _| Err(cx.unsupported("TypedArray.prototype.byteOffset"))),
    getter("length", |cx, _| Err(cx.unsupported("TypedArray.prototype.length"))),
    unsupported_method("entries", 0, "TypedArray.prototype.entries"),
    unsupported_method("keys", 0, "TypedArray.prototype.keys"),
    unsupported_method("values", 0, "TypedArray.prototype.values"),
    unsupported_method("at", 1, "TypedArray.prototype.at"),
    unsupported_method("copyWithin", 2, "TypedArray.prototype.copyWithin"),
    unsupported_method("every", 1, "TypedArray.prototype.every"),
    unsupported_method("fill", 1, "TypedArray.prototype.fill"),
    unsupported_method("filter", 1, "TypedArray.prototype.filter"),
    unsupported_method("find", 1, "TypedArray.prototype.find"),
    unsupported_method("findIndex", 1, "TypedArray.prototype.findIndex"),
    unsupported_method("findLast", 1, "TypedArray.prototype.findLast"),
    unsupported_method("findLastIndex", 1, "TypedArray.prototype.findLastIndex"),
    unsupported_method("forEach", 1, "TypedArray.prototype.forEach"),
    unsupported_method("includes", 1, "TypedArray.prototype.includes"),
    unsupported_method("indexOf", 1, "TypedArray.prototype.indexOf"),
    unsupported_method("join", 1, "TypedArray.prototype.join"),
    unsupported_method("lastIndexOf", 1, "TypedArray.prototype.lastIndexOf"),
    unsupported_method("map", 1, "TypedArray.prototype.map"),
    unsupported_method("reverse", 0, "TypedArray.prototype.reverse"),
    unsupported_method("reduce", 1, "TypedArray.prototype.reduce"),
    unsupported_method("reduceRight", 1, "TypedArray.prototype.reduceRight"),
    unsupported_method("set", 1, "TypedArray.prototype.set"),
    unsupported_method("slice", 2, "TypedArray.prototype.slice"),
    unsupported_method("some", 1, "TypedArray.prototype.some"),
    unsupported_method("sort", 1, "TypedArray.prototype.sort"),
    unsupported_method("subarray", 2, "TypedArray.prototype.subarray"),
    unsupported_method("toReversed", 0, "TypedArray.prototype.toReversed"),
    unsupported_method("toSorted", 1, "TypedArray.prototype.toSorted"),
    unsupported_method("with", 2, "TypedArray.prototype.with"),
    unsupported_method("toLocaleString", 0, "TypedArray.prototype.toLocaleString"),
    Entry::new(EntryKey::Name("toString"), EntryValue::Intrinsic(Intrinsic::ArrayPrototypeToString), Attributes::METHOD),
    getter("", |cx, _| Err(cx.unsupported("TypedArray.prototype.Symbol.toStringTag"))).symbol(Symbol::ToStringTag),
    Entry::new(EntryKey::Name(""), EntryValue::Alias("values"), Attributes::METHOD).symbol(Symbol::Iterator),
];

pub const TYPED_ARRAY: Constructor = constructor("TypedArray", 0, |cx, _| Err(cx.unsupported("TypedArray")),
    TYPED_ARRAY_STATICS, TYPED_ARRAY_PROTOTYPE);

const UINT8_ARRAY_STATICS: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(1.0), Attributes::CONSTANT),
    unsupported_method("fromBase64", 1, "Uint8Array.fromBase64"),
    unsupported_method("fromHex", 1, "Uint8Array.fromHex"),
];

const UINT8_ARRAY_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(1.0), Attributes::CONSTANT),
    unsupported_method("toBase64", 0, "Uint8Array.prototype.toBase64"),
    unsupported_method("setFromBase64", 1, "Uint8Array.prototype.setFromBase64"),
    unsupported_method("toHex", 0, "Uint8Array.prototype.toHex"),
    unsupported_method("setFromHex", 1, "Uint8Array.prototype.setFromHex"),
];

pub const UINT8_ARRAY: Constructor = constructor("Uint8Array", 3, |cx, _| Err(cx.unsupported("Uint8Array")),
    UINT8_ARRAY_STATICS, UINT8_ARRAY_PROTOTYPE).parent(Intrinsic::TypedArray);

const UINT8_CLAMPED_ARRAY_STATICS: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(1.0), Attributes::CONSTANT),
];

const UINT8_CLAMPED_ARRAY_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(1.0), Attributes::CONSTANT),
];

pub const UINT8_CLAMPED_ARRAY: Constructor = constructor("Uint8ClampedArray", 3, |cx, _| Err(cx.unsupported("Uint8ClampedArray")),
    UINT8_CLAMPED_ARRAY_STATICS, UINT8_CLAMPED_ARRAY_PROTOTYPE).parent(Intrinsic::TypedArray);

const INT8_ARRAY_STATICS: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(1.0), Attributes::CONSTANT),
];

const INT8_ARRAY_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(1.0), Attributes::CONSTANT),
];

pub const INT8_ARRAY: Constructor = constructor("Int8Array", 3, |cx, _| Err(cx.unsupported("Int8Array")),
    INT8_ARRAY_STATICS, INT8_ARRAY_PROTOTYPE).parent(Intrinsic::TypedArray);

const UINT16_ARRAY_STATICS: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(2.0), Attributes::CONSTANT),
];

const UINT16_ARRAY_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(2.0), Attributes::CONSTANT),
];

pub const UINT16_ARRAY: Constructor = constructor("Uint16Array", 3, |cx, _| Err(cx.unsupported("Uint16Array")),
    UINT16_ARRAY_STATICS, UINT16_ARRAY_PROTOTYPE).parent(Intrinsic::TypedArray);

const INT16_ARRAY_STATICS: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(2.0), Attributes::CONSTANT),
];

const INT16_ARRAY_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(2.0), Attributes::CONSTANT),
];

pub const INT16_ARRAY: Constructor = constructor("Int16Array", 3, |cx, _| Err(cx.unsupported("Int16Array")),
    INT16_ARRAY_STATICS, INT16_ARRAY_PROTOTYPE).parent(Intrinsic::TypedArray);

const UINT32_ARRAY_STATICS: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(4.0), Attributes::CONSTANT),
];

const UINT32_ARRAY_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(4.0), Attributes::CONSTANT),
];

pub const UINT32_ARRAY: Constructor = constructor("Uint32Array", 3, |cx, _| Err(cx.unsupported("Uint32Array")),
    UINT32_ARRAY_STATICS, UINT32_ARRAY_PROTOTYPE).parent(Intrinsic::TypedArray);

const INT32_ARRAY_STATICS: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(4.0), Attributes::CONSTANT),
];

const INT32_ARRAY_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(4.0), Attributes::CONSTANT),
];

pub const INT32_ARRAY: Constructor = constructor("Int32Array", 3, |cx, _| Err(cx.unsupported("Int32Array")),
    INT32_ARRAY_STATICS, INT32_ARRAY_PROTOTYPE).parent(Intrinsic::TypedArray);

const FLOAT16_ARRAY_STATICS: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(2.0), Attributes::CONSTANT),
];

const FLOAT16_ARRAY_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(2.0), Attributes::CONSTANT),
];

pub const FLOAT16_ARRAY: Constructor = constructor("Float16Array", 3, |cx, _| Err(cx.unsupported("Float16Array")),
    FLOAT16_ARRAY_STATICS, FLOAT16_ARRAY_PROTOTYPE).parent(Intrinsic::TypedArray);

const FLOAT32_ARRAY_STATICS: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(4.0), Attributes::CONSTANT),
];

const FLOAT32_ARRAY_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(4.0), Attributes::CONSTANT),
];

pub const FLOAT32_ARRAY: Constructor = constructor("Float32Array", 3, |cx, _| Err(cx.unsupported("Float32Array")),
    FLOAT32_ARRAY_STATICS, FLOAT32_ARRAY_PROTOTYPE).parent(Intrinsic::TypedArray);

const FLOAT64_ARRAY_STATICS: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(8.0), Attributes::CONSTANT),
];

const FLOAT64_ARRAY_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(8.0), Attributes::CONSTANT),
];

pub const FLOAT64_ARRAY: Constructor = constructor("Float64Array", 3, |cx, _| Err(cx.unsupported("Float64Array")),
    FLOAT64_ARRAY_STATICS, FLOAT64_ARRAY_PROTOTYPE).parent(Intrinsic::TypedArray);

const BIG_INT64_ARRAY_STATICS: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(8.0), Attributes::CONSTANT),
];

const BIG_INT64_ARRAY_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(8.0), Attributes::CONSTANT),
];

pub const BIG_INT64_ARRAY: Constructor = constructor("BigInt64Array", 3, |cx, _| Err(cx.unsupported("BigInt64Array")),
    BIG_INT64_ARRAY_STATICS, BIG_INT64_ARRAY_PROTOTYPE).parent(Intrinsic::TypedArray);

const BIG_UINT64_ARRAY_STATICS: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(8.0), Attributes::CONSTANT),
];

const BIG_UINT64_ARRAY_PROTOTYPE: &[Entry] = &[
    Entry::new(EntryKey::Name("BYTES_PER_ELEMENT"), EntryValue::Number(8.0), Attributes::CONSTANT),
];

pub const BIG_UINT64_ARRAY: Constructor = constructor("BigUint64Array", 3, |cx, _| Err(cx.unsupported("BigUint64Array")),
    BIG_UINT64_ARRAY_STATICS, BIG_UINT64_ARRAY_PROTOTYPE).parent(Intrinsic::TypedArray);
