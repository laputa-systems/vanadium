//! Partial port of V8 src/builtins/builtins-string-gen.cc: string conversion and construction.

use js_runtime::{Args, Constructor, Context, Intrinsic, JsResult, JsSymbol, PrimitiveWrapper, Value, constructor};

fn construct(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let target = args.new_target();
    let value = args.get(0);
    if target.same_bits(Value::undefined()) && value.downcast::<JsSymbol>().is_some() {
        return Err(cx.unsupported("SymbolDescriptiveString"));
    }
    let text = if args.count() == 0 { cx.string("")? } else { cx.to_string(value)? };
    if target.same_bits(Value::undefined()) { return Ok(text); }
    let mut proto = cx.get(target, cx.key("prototype")?)?;
    if proto.downcast::<js_runtime::Object>().is_none() { proto = cx.intrinsic(Intrinsic::StringPrototype); }
    Ok(cx.heap().try_alloc(PrimitiveWrapper::new(cx.object_base(proto, None)?, text))?.into())
}

pub const STRING: Constructor = constructor("String", 1, construct, &[], &[]);
