//! Partial port of V8 src/interpreter/interpreter-generator.cc: missing generators, classes and async execution.

use js_parser::Op;
use js_runtime::{BigInt, Context, Gc, Hint, JsResult, JsString, JsSymbol, Limit, Object, Value};

pub(super) fn numeric(cx: &Context, value: Value) -> JsResult<Value> {
    let value = cx.to_primitive(value, Hint::Number)?;
    if value.downcast::<BigInt>().is_some() { Ok(value) } else { Ok(Value::number(cx.to_number(value)?)) }
}

pub(super) fn unary(cx: &Context, op: Op, value: Value) -> JsResult<Value> {
    Ok(match op {
        Op::Not => Value::bool(!cx.to_boolean(value)),
        Op::TypeOf => cx.string(cx.type_of(value))?,
        Op::Sub | Op::Increment | Op::Decrement => {
            let value = numeric(cx, value)?;
            if let Some(n) = value.as_number() {
                Value::number(match op { Op::Sub => -n, Op::Increment => n + 1., _ => n - 1. })
            } else {
                let one = js_numbers::BigInt::parse(&[49], || cx.poll())?.ok_or(Limit)?;
                let n = value.downcast::<BigInt>().and_then(Gc::borrow).ok_or(Limit)?.number.get().get();
                let next = match op {
                    Op::Increment => n.add(&one, || cx.poll())?,
                    Op::Decrement => n.subtract(&one, || cx.poll())?,
                    _ => js_numbers::BigInt::parse(&[48], || cx.poll())?.ok_or(Limit)?.subtract(&n, || cx.poll())?,
                };
                cx.bigint(next.ok_or_else(|| cx.range_error("Maximum BigInt size exceeded"))?)?
            }
        }
        Op::BitNot => Value::number((!js_numbers::to_int32(cx.to_number(value)?)) as f64),
        Op::Add => Value::number(cx.to_number(value)?),
        Op::Void => Value::undefined(),
        _ => return Err(cx.unsupported(op.as_str())),
    })
}

fn equal(cx: &Context, mut a: Value, mut b: Value) -> JsResult<bool> {
    let nullish = |v: Value| v.same_bits(Value::undefined()) || v.same_bits(Value::null());
    loop {
        cx.poll()?;
        if nullish(a) { return Ok(nullish(b) || cx.is_undetectable(b)); }
        if nullish(b) { return Ok(cx.is_undetectable(a)); }
        if a.downcast::<Object>().is_some() {
            if b.downcast::<Object>().is_some() { return Ok(a.same_bits(b)); }
            a = cx.to_primitive(a, Hint::Default)?;
        } else if b.downcast::<Object>().is_some() { b = cx.to_primitive(b, Hint::Default)?; }
        else if cx.type_of(a) == cx.type_of(b) { return Ok(cx.strict_equals(a, b)); }
        else if a.downcast::<JsSymbol>().is_some() || b.downcast::<JsSymbol>().is_some() { return Ok(false); }
        else if a.downcast::<BigInt>().is_some() || b.downcast::<BigInt>().is_some() {
            return Err(cx.unsupported("mixed BigInt comparison"));
        } else { return Ok(cx.to_number(a)? == cx.to_number(b)?); }
    }
}

pub(super) fn binary(cx: &Context, op: Op, left: Value, acc: Value) -> JsResult<Value> {
    Ok(match op {
        Op::Lt | Op::Le | Op::Gt | Op::Ge => {
            let a = cx.to_primitive(left, Hint::Number)?;
            let b = cx.to_primitive(acc, Hint::Number)?;
            let order = if a.downcast::<JsString>().is_some() && b.downcast::<JsString>().is_some() {
                cx.with_str(a, |x| cx.with_str(b, |y| Some(x.cmp(y))))??
            } else { cx.to_number(a)?.partial_cmp(&cx.to_number(b)?) };
            Value::bool(order.is_some_and(|cmp| match op {
                Op::Lt => cmp.is_lt(), Op::Le => cmp.is_le(), Op::Gt => cmp.is_gt(), _ => cmp.is_ge(),
            }))
        }
        Op::StrictEq => Value::bool(cx.strict_equals(left, acc)),
        Op::StrictNe => Value::bool(!cx.strict_equals(left, acc)),
        Op::Add => cx.add(left, acc)?,
        Op::Div => Value::number(cx.to_number(left)? / cx.to_number(acc)?),
        Op::Sub => Value::number(cx.to_number(left)? - cx.to_number(acc)?),
        Op::Mul => Value::number(cx.to_number(left)? * cx.to_number(acc)?),
        Op::Comma => acc,
        Op::In => {
            if acc.downcast::<Object>().is_none() { return Err(cx.type_error("Cannot use 'in' operator")); }
            Value::bool(cx.has(acc, cx.to_property_key(left)?)?)
        }
        Op::InstanceOf => Value::bool(cx.instance_of(left, acc)?),
        Op::Eq | Op::Ne => Value::bool(equal(cx, left, acc)? == (op == Op::Eq)),
        Op::Rem => Value::number(cx.to_number(left)? % cx.to_number(acc)?),
        Op::Pow => Value::number(js_numbers::pow(cx.to_number(left)?, cx.to_number(acc)?)),
        Op::BitAnd | Op::BitOr | Op::BitXor | Op::Shl | Op::Shr | Op::UShr => {
            let a = js_numbers::to_int32(cx.to_number(left)?);
            let b = js_numbers::to_int32(cx.to_number(acc)?);
            let shift = (b & 31) as u32;
            Value::number(match op {
                Op::BitAnd => (a & b) as f64,
                Op::BitOr => (a | b) as f64,
                Op::BitXor => (a ^ b) as f64,
                Op::Shl => (a << shift) as f64,
                Op::Shr => (a >> shift) as f64,
                _ => ((a as u32) >> shift) as f64,
            })
        }
        _ => return Err(cx.unsupported(op.as_str())),
    })
}
