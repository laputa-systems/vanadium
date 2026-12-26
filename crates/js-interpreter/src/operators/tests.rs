use super::{binary, unary};
use js_numbers::BigInt;
use js_parser::Op;
use js_runtime::{Context, JsResult, Stop, Symbol, Value};

#[test]
fn numeric_conversions_preserve_order_and_abrupt_completion() -> JsResult<()> {
    let cx = Context::new(4 << 20, true)?;
    let left = cx.object()?;
    let right = cx.object()?;
    let convert = cx.well_known(Symbol::ToPrimitive)?;
    cx.define(left, convert, cx.native_function(|cx, args| {
        assert!(cx.strict_equals(args.get(0), cx.string("number")?));
        cx.set_state(Value::number(1.));
        cx.bigint(7.into())
    }, &[])?)?;
    cx.define(right, convert, cx.native_function(|cx, _| {
        assert_eq!(cx.state().as_number(), Some(1.));
        cx.set_state(Value::number(2.));
        Err(cx.throw(Value::number(37.)))
    }, &[])?)?;
    for op in [Op::Sub, Op::Mul, Op::Div, Op::Rem, Op::Pow, Op::Shl, Op::Shr, Op::UShr,
        Op::BitAnd, Op::BitOr, Op::BitXor, Op::Gt, Op::Le] {
        cx.set_state(Value::undefined());
        let error = binary(&cx, op, left, right).unwrap_err().exception()?;
        assert_eq!(error.as_number(), Some(37.), "{op:?}");
        assert_eq!(cx.state().as_number(), Some(2.));
    }
    cx.set_state(Value::undefined());
    let symbol = cx.symbol(Value::undefined())?;
    let error = binary(&cx, Op::Sub, symbol, right).unwrap_err().exception()?;
    assert!(cx.strict_equals(cx.get(error, cx.key("name")?)?, cx.string("TypeError")?));
    assert!(cx.state().same_bits(Value::undefined()));
    Ok(())
}

#[test]
fn bigint_arithmetic_and_bit_operations_preserve_signs() -> JsResult<()> {
    let cx = Context::new(4 << 20, true)?;
    for (op, x, y, expected) in [
        (Op::Sub, 3, 5, -2), (Op::Mul, -7, 3, -21), (Op::Div, -7, 3, -2),
        (Op::Rem, -7, 3, -1), (Op::Pow, -3, 3, -27), (Op::Pow, 0, 0, 1),
        (Op::BitAnd, -2, 7, 6), (Op::BitOr, -8, 2, -6), (Op::BitXor, -1, 7, -8),
        (Op::Shr, -7, 1, -4), (Op::Shl, -7, -1, -4), (Op::Shr, 3, -3, 24),
    ] {
        let result = binary(&cx, op, cx.bigint(BigInt::from(x))?, cx.bigint(BigInt::from(y))?)?;
        assert!(cx.strict_equals(result, cx.bigint(BigInt::from(expected))?), "{x} {op:?} {y}");
    }
    for (op, expected) in [(Op::Sub, 3), (Op::BitNot, 2), (Op::Increment, -2), (Op::Decrement, -4)] {
        let result = unary(&cx, op, cx.bigint((-3).into())?)?;
        assert!(cx.strict_equals(result, cx.bigint(BigInt::from(expected))?), "{op:?}");
    }
    Ok(())
}

#[test]
fn bigint_comparison_never_rounds_through_a_double() -> JsResult<()> {
    let cx = Context::new(4 << 20, true)?;
    let high = cx.bigint(9_007_199_254_740_993i64.into())?;
    let rounded = Value::number(9_007_199_254_740_992.);
    let decimal = cx.string("9007199254740993")?;
    let invalid = cx.string("1.0")?;
    let nan = Value::number(f64::NAN);
    for (op, x, y, expected) in [
        (Op::Gt, high, rounded, true), (Op::Lt, rounded, high, true), (Op::Eq, rounded, high, false),
        (Op::Eq, high, decimal, true), (Op::Ge, decimal, high, true), (Op::Le, high, invalid, false),
        (Op::Ge, invalid, high, false), (Op::Ne, high, nan, true), (Op::Lt, high, nan, false),
        (Op::Eq, cx.bigint(1.into())?, Value::bool(true), true),
        (Op::Eq, cx.string("0xFF")?, cx.bigint(255.into())?, true),
    ] {
        assert_eq!(binary(&cx, op, x, y)?.as_bool(), Some(expected), "{op:?}");
    }
    Ok(())
}

#[test]
fn bigint_errors_and_termination_stay_distinct() -> JsResult<()> {
    let cx = Context::new(4 << 20, true)?;
    let one = cx.bigint(1.into())?;
    let zero = cx.bigint(0.into())?;
    for (op, rhs, expected) in [
        (Op::Div, zero, "RangeError"), (Op::Rem, zero, "RangeError"),
        (Op::Pow, cx.bigint((-1).into())?, "RangeError"), (Op::UShr, one, "TypeError"),
        (Op::Sub, Value::number(1.), "TypeError"), (Op::Shl, Value::number(1.), "TypeError"),
        (Op::Shl, cx.bigint(i64::MAX.into())?, "RangeError"),
    ] {
        let error = binary(&cx, op, one, rhs).unwrap_err().exception()?;
        assert!(cx.strict_equals(cx.get(error, cx.key("name")?)?, cx.string(expected)?), "{op:?}");
    }
    let error = unary(&cx, Op::Add, one).unwrap_err().exception()?;
    assert!(cx.strict_equals(cx.get(error, cx.key("name")?)?, cx.string("TypeError")?));
    cx.termination_flag().request();
    assert!(binary(&cx, Op::Mul, one, one).unwrap_err().exception().is_err());
    assert_eq!(cx.take_stop(), Some(Stop::Terminated));
    Ok(())
}
