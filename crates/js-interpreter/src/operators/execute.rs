//! Partial port of V8 src/interpreter/interpreter-generator.cc: missing generators, classes and async execution.
//! Partial port of V8 src/ic/binary-op-assembler.cc: numeric dispatch without feedback or fast paths.
//! Partial port of V8 src/runtime/runtime-bigint.cc: comparisons without constructor or conversion builtins.

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

use std::cmp::Ordering;
use js_numbers::BigInt as Integer;
use js_parser::Op;
use js_runtime::{BigInt, Context, Gc, Hint, JsResult, JsString, JsSymbol, Object, Shared, Value};

pub(super) fn numeric(cx: &Context, value: Value) -> JsResult<Value> {
    let value = cx.to_primitive(value, Hint::Number)?;
    if value.downcast::<BigInt>().is_some() { Ok(value) } else { Ok(Value::number(cx.to_number(value)?)) }
}

fn integer(value: Gc<BigInt>) -> Shared<Integer> {
    value.borrow().expect("the operand keeps its BigInt live").number.get()
}

fn bigint_result(cx: &Context, value: Option<Integer>) -> JsResult<Value> {
    cx.bigint(value.ok_or_else(|| cx.range_error("Maximum BigInt size exceeded"))?)
}

pub(super) fn unary(cx: &Context, op: Op, value: Value) -> JsResult<Value> {
    Ok(match op {
        Op::Not => Value::bool(!cx.to_boolean(value)),
        Op::TypeOf => cx.string(cx.type_of(value))?,
        Op::Sub | Op::Increment | Op::Decrement | Op::BitNot => {
            let value = numeric(cx, value)?;
            if let Some(n) = value.downcast::<BigInt>() {
                let n = integer(n).get();
                let poll = || cx.poll();
                bigint_result(cx, match op {
                    Op::Increment => n.add(&Integer::from(1), poll)?,
                    Op::Decrement => n.subtract(&Integer::from(1), poll)?,
                    Op::BitNot => n.bitwise_not(poll)?,
                    _ => Integer::default().subtract(&n, poll)?,
                })?
            } else {
                let n = value.as_number().expect("ToNumeric always returns a Number or BigInt");
                Value::number(match op {
                    Op::Sub => -n,
                    Op::Increment => n + 1.,
                    Op::Decrement => n - 1.,
                    _ => (!js_numbers::to_int32(n)) as f64,
                })
            }
        }
        Op::Add => Value::number(cx.to_number(value)?),
        Op::Void => Value::undefined(),
        _ => return Err(cx.unsupported(op.as_str())),
    })
}

fn compare_integer(cx: &Context, left: Gc<BigInt>, right: Value) -> JsResult<Option<Ordering>> {
    let n = integer(left).get();
    let poll = || cx.poll();
    if let Some(rhs) = right.downcast::<BigInt>() {
        return Ok(Some(n.compare(&integer(rhs).get(), poll)?));
    }
    if right.downcast::<JsString>().is_some() {
        let Some(rhs) = cx.with_str(right, |s| Integer::parse(s, poll))?? else { return Ok(None); };
        return Ok(Some(n.compare(&rhs, poll)?));
    }
    n.compare_number(cx.to_number(right)?, poll)
}

// Both inputs are primitive. Invalid integer text and NaN are unordered.
fn compare(cx: &Context, a: Value, b: Value) -> JsResult<Option<Ordering>> {
    if let Some(n) = a.downcast::<BigInt>() { return compare_integer(cx, n, b); }
    if let Some(n) = b.downcast::<BigInt>() { return Ok(compare_integer(cx, n, a)?.map(Ordering::reverse)); }
    if a.downcast::<JsString>().is_some() && b.downcast::<JsString>().is_some() {
        return cx.with_str(a, |x| cx.with_str(b, |y| Some(x.cmp(y))))?;
    }
    Ok(cx.to_number(a)?.partial_cmp(&cx.to_number(b)?))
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
        else if a.downcast::<JsSymbol>().is_some() || b.downcast::<JsSymbol>().is_some() {
            return Ok(a.same_bits(b));
        } else { return Ok(compare(cx, a, b)? == Some(Ordering::Equal)); }
    }
}

fn arithmetic(cx: &Context, op: Op, left: Value, right: Value) -> JsResult<Value> {
    // A BigInt on the left is a valid numeric operand. Convert the right operand
    // before rejecting mixed types or a logical right shift of two BigInts.
    let a = numeric(cx, left)?;
    let b = numeric(cx, right)?;
    if let (Some(x), Some(y)) = (a.as_number(), b.as_number()) {
        return Ok(Value::number(match op {
            Op::Div => x / y,
            Op::Sub => x - y,
            Op::Mul => x * y,
            Op::Rem => x % y,
            Op::Pow => js_numbers::pow(x, y),
            Op::BitAnd => (js_numbers::to_int32(x) & js_numbers::to_int32(y)) as f64,
            Op::BitOr => (js_numbers::to_int32(x) | js_numbers::to_int32(y)) as f64,
            Op::BitXor => (js_numbers::to_int32(x) ^ js_numbers::to_int32(y)) as f64,
            Op::Shl => js_numbers::to_int32(x).wrapping_shl(js_numbers::to_uint32(y)) as f64,
            Op::Shr => js_numbers::to_int32(x).wrapping_shr(js_numbers::to_uint32(y)) as f64,
            Op::UShr => js_numbers::to_uint32(x).wrapping_shr(js_numbers::to_uint32(y)) as f64,
            _ => return Err(cx.unsupported(op.as_str())),
        }));
    }
    let (Some(x), Some(y)) = (a.downcast::<BigInt>(), b.downcast::<BigInt>()) else {
        return Err(cx.type_error("Cannot mix BigInt and other types, use explicit conversions"));
    };
    let x = integer(x).get();
    let y = integer(y).get();
    let poll = || cx.poll();
    bigint_result(cx, match op {
        Op::Sub => x.subtract(&y, poll)?,
        Op::Mul => x.multiply(&y, poll)?,
        Op::Div | Op::Rem => {
            let (quotient, remainder) = x.div_rem(&y, poll)?.ok_or_else(|| cx.range_error("Division by zero"))?;
            Some(if op == Op::Div { quotient } else { remainder })
        }
        Op::Pow if y.is_negative() => return Err(cx.range_error("Exponent must be positive")),
        Op::Pow => x.exponentiate(&y, poll)?,
        Op::BitAnd => x.bitwise_and(&y, poll)?,
        Op::BitOr => x.bitwise_or(&y, poll)?,
        Op::BitXor => x.bitwise_xor(&y, poll)?,
        Op::Shl => x.left_shift(&y, poll)?,
        Op::Shr => x.right_shift(&y, poll)?,
        Op::UShr => return Err(cx.type_error("BigInts have no unsigned right shift, use >> instead")),
        _ => return Err(cx.unsupported(op.as_str())),
    })
}

pub(super) fn binary(cx: &Context, op: Op, left: Value, acc: Value) -> JsResult<Value> {
    Ok(match op {
        Op::Lt | Op::Le | Op::Gt | Op::Ge => {
            let a = cx.to_primitive(left, Hint::Number)?;
            let b = cx.to_primitive(acc, Hint::Number)?;
            Value::bool(compare(cx, a, b)?.is_some_and(|cmp| match op {
                Op::Lt => cmp.is_lt(), Op::Le => cmp.is_le(), Op::Gt => cmp.is_gt(), _ => cmp.is_ge(),
            }))
        }
        Op::StrictEq => Value::bool(cx.strict_equals(left, acc)),
        Op::StrictNe => Value::bool(!cx.strict_equals(left, acc)),
        Op::Add => cx.add(left, acc)?,
        Op::Div | Op::Sub | Op::Mul | Op::Rem | Op::Pow | Op::BitAnd | Op::BitOr | Op::BitXor |
        Op::Shl | Op::Shr | Op::UShr => arithmetic(cx, op, left, acc)?,
        Op::Comma => acc,
        Op::In => {
            if acc.downcast::<Object>().is_none() { return Err(cx.type_error("Cannot use 'in' operator")); }
            Value::bool(cx.has(acc, cx.to_property_key(left)?)?)
        }
        Op::InstanceOf => Value::bool(cx.instance_of(left, acc)?),
        Op::Eq | Op::Ne => Value::bool(equal(cx, left, acc)? == (op == Op::Eq)),
        _ => return Err(cx.unsupported(op.as_str())),
    })
}
