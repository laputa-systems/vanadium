//! Intrinsic tables for symbol.

use js_runtime::{
    Args, Attributes, Constructor, Context, Entry, EntryKey, EntryValue, Gc, JsResult, JsSymbol,
    Limit, Symbol, Value, constructor, getter, method, unsupported_method,
};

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
    method("toString", 0, |cx, args| cx.symbol_description(unwrap(cx, args)?)),
    method("valueOf", 0, unwrap),
    getter("description", |cx, args| Ok(unwrap(cx, args)?.downcast::<JsSymbol>().and_then(Gc::borrow).ok_or(Limit)?.description.get())),
    Entry::new(EntryKey::Name(""), EntryValue::Text("Symbol"), Attributes::TAG).symbol(Symbol::ToStringTag),
    method("", 1, unwrap).symbol(Symbol::ToPrimitive).attributes(Attributes::TAG),
];

pub const SYMBOL: Constructor = constructor("Symbol", 0, construct,
    SYMBOL_STATICS, SYMBOL_PROTOTYPE);

fn unwrap(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let value = cx.unwrap_primitive(args.this());
    if value.downcast::<JsSymbol>().is_none() { return Err(cx.type_error("Symbol expected")); }
    Ok(value)
}

fn construct(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let description = args.get(0);
    cx.symbol(if description.same_bits(Value::undefined()) { description } else { cx.to_string(description)? })
}
