//! Intrinsic tables for json.

use js_runtime::{
    Args, Attributes, BigInt, Context, Entry, EntryKey, EntryValue, JsResult, JsString, JsSymbol,
    Limit, Object, Symbol, Value, method, unsupported_method,
};

fn stringify(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let value = args.get(0);
    if !args.get(1).same_bits(Value::undefined()) || !args.get(2).same_bits(Value::undefined()) {
        return Err(cx.unsupported("JSON.stringify options"));
    }
    if value.downcast::<JsString>().is_some() {
        let mut text = String::from("\"");
        cx.with_str(value, |units| -> JsResult<()> {
            use std::fmt::Write;
            for ch in char::decode_utf16(units.iter().copied()) {
                cx.poll()?;
                match ch {
                    Ok('"') => text.push_str("\\\""),
                    Ok('\\') => text.push_str("\\\\"),
                    Ok('\n') => text.push_str("\\n"),
                    Ok('\r') => text.push_str("\\r"),
                    Ok('\t') => text.push_str("\\t"),
                    Ok('\u{8}') => text.push_str("\\b"),
                    Ok('\u{c}') => text.push_str("\\f"),
                    Ok(c) if c >= ' ' => text.push(c),
                    other => {
                        let unit = other.map_or_else(|e| e.unpaired_surrogate(), |c| c as u16);
                        write!(text, "\\u{unit:04x}").map_err(|_| Limit)?;
                    }
                }
            }
            Ok(())
        })??;
        text.push('"');
        return cx.string(&text);
    }
    if value.downcast::<Object>().is_some() || value.downcast::<BigInt>().is_some() {
        return Err(cx.unsupported("JSON.stringify objects"));
    }
    if value.same_bits(Value::undefined()) || value.downcast::<JsSymbol>().is_some() { return Ok(Value::undefined()); }
    if value.as_number().is_some_and(|n| !n.is_finite()) { return cx.string("null"); }
    cx.to_string(value)
}

pub const JSON: &[Entry] = &[
    unsupported_method("parse", 2, "JSON.parse"),
    method("stringify", 3, stringify),
    unsupported_method("rawJSON", 1, "JSON.rawJSON"),
    unsupported_method("isRawJSON", 1, "JSON.isRawJSON"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("JSON"), Attributes::TAG).symbol(Symbol::ToStringTag),
];
