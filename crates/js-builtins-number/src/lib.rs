//! Intrinsic tables for number.

use js_runtime::*;

const NUMBER_STATICS: &[Entry] = &[
    unsupported_method("isFinite", 1, "Number.isFinite"),
    unsupported_method("isInteger", 1, "Number.isInteger"),
    unsupported_method("isNaN", 1, "Number.isNaN"),
    unsupported_method("isSafeInteger", 1, "Number.isSafeInteger"),
    unsupported_method("parseFloat", 1, "Number.parseFloat"),
    unsupported_method("parseInt", 2, "Number.parseInt"),
    Entry::new(EntryKey::Name("MAX_VALUE"), EntryValue::Number(f64::MAX), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("MIN_VALUE"), EntryValue::Number(f64::from_bits(1)), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("NaN"), EntryValue::Number(f64::NAN), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("NEGATIVE_INFINITY"), EntryValue::Number(f64::NEG_INFINITY), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("POSITIVE_INFINITY"), EntryValue::Number(f64::INFINITY), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("MAX_SAFE_INTEGER"), EntryValue::Number(9007199254740991.0), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("MIN_SAFE_INTEGER"), EntryValue::Number(-9007199254740991.0), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("EPSILON"), EntryValue::Number(f64::EPSILON), Attributes::CONSTANT),
];

const NUMBER_PROTOTYPE: &[Entry] = &[
    unsupported_method("toExponential", 1, "Number.prototype.toExponential"),
    unsupported_method("toFixed", 1, "Number.prototype.toFixed"),
    unsupported_method("toPrecision", 1, "Number.prototype.toPrecision"),
    unsupported_method("toString", 1, "Number.prototype.toString"),
    unsupported_method("valueOf", 0, "Number.prototype.valueOf"),
    unsupported_method("toLocaleString", 0, "Number.prototype.toLocaleString"),
];

pub const NUMBER: Constructor = constructor("Number", 1, |cx, _| Err(cx.unsupported("Number")),
    NUMBER_STATICS, NUMBER_PROTOTYPE);

const BIG_INT_STATICS: &[Entry] = &[
    unsupported_method("asUintN", 2, "BigInt.asUintN"),
    unsupported_method("asIntN", 2, "BigInt.asIntN"),
];

const BIG_INT_PROTOTYPE: &[Entry] = &[
    unsupported_method("toLocaleString", 0, "BigInt.prototype.toLocaleString"),
    unsupported_method("toString", 0, "BigInt.prototype.toString"),
    unsupported_method("valueOf", 0, "BigInt.prototype.valueOf"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("BigInt"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const BIG_INT: Constructor = constructor("BigInt", 1, |cx, _| Err(cx.unsupported("BigInt")),
    BIG_INT_STATICS, BIG_INT_PROTOTYPE);

const BOOLEAN_PROTOTYPE: &[Entry] = &[
    unsupported_method("toString", 0, "Boolean.prototype.toString"),
    unsupported_method("valueOf", 0, "Boolean.prototype.valueOf"),
];

pub const BOOLEAN: Constructor = constructor("Boolean", 1, |cx, _| Err(cx.unsupported("Boolean")),
    &[], BOOLEAN_PROTOTYPE);

pub const GLOBALS: &[Entry] = &[
    unsupported_method("parseFloat", 1, "parseFloat"),
    unsupported_method("parseInt", 2, "parseInt"),
    unsupported_method("isNaN", 1, "isNaN"),
    unsupported_method("isFinite", 1, "isFinite"),
];
