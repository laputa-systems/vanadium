//! Intrinsic tables for symbol.

use js_runtime::*;

const SYMBOL_STATICS: &[Entry] = &[
    unsupported_method("for", 1, "Symbol.for"),
    unsupported_method("keyFor", 1, "Symbol.keyFor"),
    Entry::new(EntryKey::Name("asyncIterator"), EntryValue::WellKnown(Symbol::AsyncIterator), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("hasInstance"), EntryValue::WellKnown(Symbol::HasInstance), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("isConcatSpreadable"), EntryValue::WellKnown(Symbol::IsConcatSpreadable), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("iterator"), EntryValue::WellKnown(Symbol::Iterator), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("match"), EntryValue::WellKnown(Symbol::Match), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("matchAll"), EntryValue::WellKnown(Symbol::MatchAll), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("replace"), EntryValue::WellKnown(Symbol::Replace), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("search"), EntryValue::WellKnown(Symbol::Search), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("species"), EntryValue::WellKnown(Symbol::Species), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("split"), EntryValue::WellKnown(Symbol::Split), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("toPrimitive"), EntryValue::WellKnown(Symbol::ToPrimitive), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("toStringTag"), EntryValue::WellKnown(Symbol::ToStringTag), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("unscopables"), EntryValue::WellKnown(Symbol::Unscopables), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("dispose"), EntryValue::WellKnown(Symbol::Dispose), Attributes::CONSTANT),
    Entry::new(EntryKey::Name("asyncDispose"), EntryValue::WellKnown(Symbol::AsyncDispose), Attributes::CONSTANT),
];

const SYMBOL_PROTOTYPE: &[Entry] = &[
    unsupported_method("toString", 0, "Symbol.prototype.toString"),
    unsupported_method("valueOf", 0, "Symbol.prototype.valueOf"),
    getter("description", |cx, _| Err(cx.unsupported("Symbol.prototype.description"))),
    Entry::new(EntryKey::Name(""), EntryValue::Text("Symbol"), Attributes::TAG).symbol(Symbol::ToStringTag),
    unsupported_method("", 1, "Symbol.prototype.Symbol.toPrimitive").symbol(Symbol::ToPrimitive).attributes(Attributes::TAG),
];

pub const SYMBOL: Constructor = constructor("Symbol", 0, |cx, _| Err(cx.unsupported("Symbol")),
    SYMBOL_STATICS, SYMBOL_PROTOTYPE);
