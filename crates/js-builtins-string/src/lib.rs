//! Partial port of V8 src/builtins/builtins-string-gen.cc: string conversion and construction.

use js_runtime::{
    Args, Attributes, Constructor, Context, Entry, EntryKey, EntryValue, Intrinsic, JsResult,
    JsString, JsSymbol, PrimitiveWrapper, Symbol, Value, constant, constructor, method,
    unsupported_method,
};

fn construct(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let target = args.new_target();
    let value = args.get(0);
    if target.same_bits(Value::undefined()) && value.downcast::<JsSymbol>().is_some() {
        return cx.symbol_description(value);
    }
    let text = if args.count() == 0 { cx.string("")? } else { cx.to_string(value)? };
    if target.same_bits(Value::undefined()) { return Ok(text); }
    let mut proto = cx.get(target, cx.key("prototype")?)?;
    if proto.downcast::<js_runtime::Object>().is_none() { proto = cx.intrinsic(Intrinsic::StringPrototype); }
    Ok(cx.heap().try_alloc(PrimitiveWrapper::new(cx.object_base(proto, None)?, text))?.into())
}


const STRING_STATICS: &[Entry] = &[
    unsupported_method("fromCharCode", 1, "String.fromCharCode"),
    unsupported_method("fromCodePoint", 1, "String.fromCodePoint"),
    unsupported_method("raw", 1, "String.raw"),
];

const STRING_PROTOTYPE: &[Entry] = &[
    unsupported_method("anchor", 1, "String.prototype.anchor"),
    unsupported_method("at", 1, "String.prototype.at"),
    unsupported_method("big", 0, "String.prototype.big"),
    unsupported_method("blink", 0, "String.prototype.blink"),
    unsupported_method("bold", 0, "String.prototype.bold"),
    unsupported_method("charAt", 1, "String.prototype.charAt"),
    unsupported_method("charCodeAt", 1, "String.prototype.charCodeAt"),
    unsupported_method("codePointAt", 1, "String.prototype.codePointAt"),
    unsupported_method("concat", 1, "String.prototype.concat"),
    unsupported_method("endsWith", 1, "String.prototype.endsWith"),
    unsupported_method("fontcolor", 1, "String.prototype.fontcolor"),
    unsupported_method("fontsize", 1, "String.prototype.fontsize"),
    unsupported_method("fixed", 0, "String.prototype.fixed"),
    unsupported_method("includes", 1, "String.prototype.includes"),
    method("indexOf", 1, index_of),
    unsupported_method("isWellFormed", 0, "String.prototype.isWellFormed"),
    unsupported_method("italics", 0, "String.prototype.italics"),
    unsupported_method("lastIndexOf", 1, "String.prototype.lastIndexOf"),
    unsupported_method("link", 1, "String.prototype.link"),
    unsupported_method("localeCompare", 1, "String.prototype.localeCompare"),
    unsupported_method("match", 1, "String.prototype.match"),
    unsupported_method("matchAll", 1, "String.prototype.matchAll"),
    unsupported_method("normalize", 0, "String.prototype.normalize"),
    unsupported_method("padEnd", 1, "String.prototype.padEnd"),
    unsupported_method("padStart", 1, "String.prototype.padStart"),
    unsupported_method("repeat", 1, "String.prototype.repeat"),
    unsupported_method("replace", 2, "String.prototype.replace"),
    unsupported_method("replaceAll", 2, "String.prototype.replaceAll"),
    unsupported_method("search", 1, "String.prototype.search"),
    method("slice", 2, slice),
    unsupported_method("small", 0, "String.prototype.small"),
    unsupported_method("split", 2, "String.prototype.split"),
    unsupported_method("strike", 0, "String.prototype.strike"),
    unsupported_method("sub", 0, "String.prototype.sub"),
    unsupported_method("substr", 2, "String.prototype.substr"),
    unsupported_method("substring", 2, "String.prototype.substring"),
    unsupported_method("sup", 0, "String.prototype.sup"),
    unsupported_method("startsWith", 1, "String.prototype.startsWith"),
    method("toString", 0, this_string),
    unsupported_method("toWellFormed", 0, "String.prototype.toWellFormed"),
    unsupported_method("trim", 0, "String.prototype.trim"),
    unsupported_method("trimStart", 0, "String.prototype.trimStart"),
    Entry::new(EntryKey::Name("trimLeft"), EntryValue::Alias("trimStart"), Attributes::METHOD),
    unsupported_method("trimEnd", 0, "String.prototype.trimEnd"),
    Entry::new(EntryKey::Name("trimRight"), EntryValue::Alias("trimEnd"), Attributes::METHOD),
    unsupported_method("toLocaleLowerCase", 0, "String.prototype.toLocaleLowerCase"),
    unsupported_method("toLocaleUpperCase", 0, "String.prototype.toLocaleUpperCase"),
    unsupported_method("toLowerCase", 0, "String.prototype.toLowerCase"),
    unsupported_method("toUpperCase", 0, "String.prototype.toUpperCase"),
    method("valueOf", 0, this_string),
    unsupported_method("", 0, "String.prototype.Symbol.iterator").symbol(Symbol::Iterator),
];

pub const STRING: Constructor = constructor("String", 1, construct,
    STRING_STATICS, STRING_PROTOTYPE);

fn index_of(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    if args.this().same_bits(Value::undefined()) || args.this().same_bits(Value::null()) {
        return Err(cx.type_error("String.prototype.indexOf called on null or undefined"));
    }
    let value = cx.to_string(args.this())?;
    let search = cx.to_string(args.get(0))?;
    let position = cx.to_integer_or_infinity(args.get(1))? as usize;
    cx.with_str(value, |s| cx.with_str(search, |needle| {
        let start = position.min(s.len());
        if needle.is_empty() { return Ok(Value::number(start as f64)); }
        for (i, window) in s.windows(needle.len()).enumerate().skip(start) {
            cx.poll()?;
            if window == needle { return Ok(Value::number(i as f64)); }
        }
        Ok(Value::number(-1.))
    }))??
}

fn this_string(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let text = cx.unwrap_primitive(args.this());
    if text.downcast::<JsString>().is_none() { return Err(cx.type_error("String expected")); }
    Ok(text)
}

fn slice(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    if args.this().same_bits(Value::undefined()) || args.this().same_bits(Value::null()) {
        return Err(cx.type_error("String.prototype.slice called on null or undefined"));
    }
    let text = cx.to_string(args.this())?;
    let length = cx.with_str(text, |units| units.len())?;
    let start = cx.relative_index(args.get(0), length)?;
    let end = if args.get(1).same_bits(Value::undefined()) { length } else { cx.relative_index(args.get(1), length)? };
    cx.with_str(text, |units| cx.utf16(units.get(start..end).unwrap_or_default()))?
}

pub const ITERATOR: &[Entry] = &[
    unsupported_method("next", 0, "String Iterator.next"),
    constant(Symbol::ToStringTag, "String Iterator"),
];
