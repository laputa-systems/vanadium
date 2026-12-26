//! Intrinsic tables for number.

use js_runtime::{
    Args, Attributes, BigInt, Constructor, Context, Entry, EntryKey, EntryValue, Gc, Hint,
    Intrinsic, JsResult, Limit, Object, PrimitiveWrapper, Symbol, Value, constructor, method,
    unsupported_method,
};

const NUMBER_STATICS: &[Entry] = &[
    method("isFinite", 1, |_, args| Ok(Value::bool(args.get(0).as_number().is_some_and(f64::is_finite)))),
    unsupported_method("isInteger", 1, "Number.isInteger"),
    method("isNaN", 1, |_, args| Ok(Value::bool(args.get(0).as_number().is_some_and(f64::is_nan)))),
    unsupported_method("isSafeInteger", 1, "Number.isSafeInteger"),
    Entry::new(EntryKey::Name("parseFloat"), EntryValue::Intrinsic(Intrinsic::ParseFloat), Attributes::METHOD),
    Entry::new(EntryKey::Name("parseInt"), EntryValue::Intrinsic(Intrinsic::ParseInt), Attributes::METHOD),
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
    method("toString", 1, number_to_string),
    method("valueOf", 0, this_number),
    unsupported_method("toLocaleString", 0, "Number.prototype.toLocaleString"),
];

pub const NUMBER: Constructor = constructor("Number", 1, number,
    NUMBER_STATICS, NUMBER_PROTOTYPE);

const BIG_INT_STATICS: &[Entry] = &[
    unsupported_method("asUintN", 2, "BigInt.asUintN"),
    unsupported_method("asIntN", 2, "BigInt.asIntN"),
];

const BIG_INT_PROTOTYPE: &[Entry] = &[
    unsupported_method("toLocaleString", 0, "BigInt.prototype.toLocaleString"),
    unsupported_method("toString", 0, "BigInt.prototype.toString"),
    method("valueOf", 0, this_bigint),
    Entry::new(EntryKey::Name(""), EntryValue::Text("BigInt"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const BIG_INT: Constructor = constructor("BigInt", 1, |cx, _| Err(cx.unsupported("BigInt")),
    BIG_INT_STATICS, BIG_INT_PROTOTYPE);

const BOOLEAN_PROTOTYPE: &[Entry] = &[
    method("toString", 0, |cx, args| cx.to_string(this_boolean(cx, args)?)),
    method("valueOf", 0, this_boolean),
];

pub const BOOLEAN: Constructor = constructor("Boolean", 1, boolean,
    &[], BOOLEAN_PROTOTYPE);

pub const GLOBALS: &[Entry] = &[
    method("parseFloat", 1, parse_float),
    method("parseInt", 2, parse_int),
    method("isNaN", 1, |cx, args| Ok(Value::bool(cx.to_number(args.get(0))?.is_nan()))),
    method("isFinite", 1, |cx, args| Ok(Value::bool(cx.to_number(args.get(0))?.is_finite()))),
];

fn number(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let value = if args.count() == 0 { Value::number(0.) }
        else {
            let primitive = cx.to_primitive(args.get(0), Hint::Number)?;
            if let Some(big) = primitive.downcast::<BigInt>().and_then(Gc::borrow) {
                Value::number(big.number.get().get().to_number())
            } else { Value::number(cx.to_number(primitive)?) }
        };
    wrapper(cx, args, value, Intrinsic::NumberPrototype)
}

fn boolean(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    wrapper(cx, args, Value::bool(cx.to_boolean(args.get(0))), Intrinsic::BooleanPrototype)
}

fn wrapper(cx: &Context, args: Args<'_>, value: Value, fallback: Intrinsic) -> JsResult<Value> {
    let target = args.new_target();
    if target.same_bits(Value::undefined()) { return Ok(value); }
    let mut proto = cx.get(target, cx.key("prototype")?)?;
    if proto.downcast::<Object>().is_none() { proto = cx.intrinsic(fallback); }
    Ok(cx.heap().try_alloc(PrimitiveWrapper::new(cx.object_base(proto, None)?, value))?.into())
}

fn this_number(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let value = cx.unwrap_primitive(args.this());
    if value.as_number().is_none() { return Err(cx.type_error("Number.prototype.valueOf requires that 'this' be a Number")); }
    Ok(value)
}

fn this_boolean(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let value = cx.unwrap_primitive(args.this());
    if value.as_bool().is_none() { return Err(cx.type_error("Boolean.prototype.valueOf requires that 'this' be a Boolean")); }
    Ok(value)
}

fn this_bigint(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let value = cx.unwrap_primitive(args.this());
    if value.downcast::<BigInt>().is_none() { return Err(cx.type_error("BigInt.prototype.valueOf requires that 'this' be a BigInt")); }
    Ok(value)
}

fn number_to_string(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let value = this_number(cx, args)?.as_number().ok_or(Limit)?;
    let radix = if args.get(0).same_bits(Value::undefined()) { 10 } else { cx.to_integer_or_infinity(args.get(0))? as u32 };
    let text = js_numbers::number_to_radix(value, radix)
        .ok_or_else(|| cx.range_error("toString() radix argument must be between 2 and 36"))?;
    cx.string(&text)
}

fn parse_int(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let string = cx.to_string(args.get(0))?;
    let radix = js_numbers::to_int32(cx.to_number(args.get(1))?);
    Ok(Value::number(cx.with_str(string, |units| js_numbers::parse_int(units, radix, || cx.poll()))??))
}

fn parse_float(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let string = cx.to_string(args.get(0))?;
    Ok(Value::number(cx.with_str(string, |units| js_numbers::parse_float(units, || cx.poll()))??))
}
