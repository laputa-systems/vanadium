use super::*;

fn poll() -> Result<(), std::convert::Infallible> {
    Ok(())
}

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn number(s: &str) -> f64 {
    string_to_number(&utf16(s), poll).unwrap()
}

fn big(s: &str) -> BigInt {
    BigInt::parse(&utf16(s), poll).unwrap().unwrap()
}

#[test]
fn strict_and_prefix_grammars() {
    assert_eq!(number("\u{feff}\u{2029}"), 0.0);
    assert_eq!(number(" -0e900 ").to_bits(), (-0.0f64).to_bits());
    assert_eq!(number("+.75E+2"), 75.0);
    assert_eq!(number("-Infinity"), f64::NEG_INFINITY);
    assert_eq!(number("0b111"), 7.0);
    assert_eq!(number("0O17"), 15.0);
    assert_eq!(number("0x20000000000001"), 9007199254740992.0);
    assert_eq!(number("0x20000000000003"), 9007199254740996.0);
    for s in ["+", ".", "-0x12", "1e-", "0b", "0xfg", "inf", "1_0", "2\u{85}", "1 2"] {
        assert!(number(s).is_nan(), "{s}");
    }
    assert!(string_to_number(&[0xd800], poll).unwrap().is_nan());
    assert_eq!(parse_float(&utf16(" -42.e-"), poll).unwrap(), -42.0);
    assert_eq!(parse_float(&utf16("0xff"), poll).unwrap(), 0.0);
    assert_eq!(parse_float(&utf16("+Infinityx"), poll).unwrap(), f64::INFINITY);
    assert_eq!(parse_int(&utf16("-0x1fg"), 0, poll).unwrap(), -31.0);
    assert_eq!(parse_int(&utf16("0x20"), 10, poll).unwrap(), 0.0);
    assert_eq!(parse_int(&utf16("z "), 36, poll).unwrap(), 35.0);
    assert!(parse_int(&utf16("1"), 37, poll).unwrap().is_nan());
}

#[test]
fn long_inputs_round_at_the_last_nonzero_digit() {
    let zeros = "0".repeat(2000);
    assert_eq!(number(&format!("9007199254740993.{zeros}1")), 9007199254740994.0);
    assert_eq!(number(&format!("1{zeros}e-2000")), 1.0);
    assert_eq!(number(&format!("0x1{zeros}")), f64::INFINITY);
    assert!(number(&format!("0x1{zeros}g")).is_nan());
    assert_eq!(number("1e-999999999999999999999"), 0.0);
}

#[test]
fn shortest_decimal_and_radix() {
    for (n, s) in [
        (-0.0, "0"), (f64::NEG_INFINITY, "-Infinity"), (1e-7, "1e-7"),
        (1e-6, "0.000001"), (1e20, "100000000000000000000"), (1e21, "1e+21"),
        (f64::from_bits(1), "5e-324"), (f64::MAX, "1.7976931348623157e+308"),
        (1000000000000000128.0, "1000000000000000100"),
        (1e15 + 0.25, "1000000000000000.2"),
    ] {
        assert_eq!(number_to_string(n), s);
        assert_eq!(number(s), n);
    }
    assert_eq!(number_to_string(f64::NAN), "NaN");
    assert_eq!(number_to_radix(-10.25, 2).as_deref(), Some("-1010.01"));
    assert_eq!(number_to_radix(255.5, 16).as_deref(), Some("ff.8"));
    assert_eq!(number_to_radix(1.0, 1), None);
}

#[test]
fn integer_and_math_edges() {
    assert_eq!(to_uint32(-1.5), u32::MAX);
    assert_eq!(to_int32(4294967295.5), -1);
    assert_eq!(to_uint32(f64::INFINITY), 0);
    assert_eq!(to_integer_or_infinity(-0.5).to_bits(), 0);
    assert_eq!(to_uint8_clamp(2.5), 2);
    assert_eq!(to_uint8_clamp(3.5), 4);
    assert_eq!(round(-0.5).to_bits(), (-0.0f64).to_bits());
    assert_eq!(round(-1.5), -1.0);
    assert_eq!(round(0.5f64.next_down()), 0.0);
    assert_eq!(sign(-0.0).to_bits(), (-0.0f64).to_bits());
    assert!(pow(1.0, f64::NAN).is_nan());
    assert!(pow(-1.0, f64::INFINITY).is_nan());
    assert_eq!(pow(f64::NAN, 0.0), 1.0);
    assert_eq!(pow(-0.0, 0.5).to_bits(), 0);
    assert_eq!(pow(f64::NEG_INFINITY, 0.5), f64::INFINITY);
}

#[test]
fn bigint_text_and_rounding() {
    assert_eq!(big(" -000 "), BigInt::default());
    assert_eq!(big(""), BigInt::default());
    for s in ["-0x1", "+0b11", "1n", ".", "1e0", "0x", "1_000", "-"] {
        assert_eq!(BigInt::parse(&utf16(s), poll).unwrap(), None);
    }
    assert_eq!(big("0x100000000000000000000000000000000"), big("340282366920938463463374607431768211456"));
    assert_eq!(big("-18446744073709551615").to_radix(16, poll).unwrap().as_deref(), Some("-ffffffffffffffff"));
    assert_eq!(big("0x100000000000008000000000000000001").to_number(), f64::from_bits((1151 << 52) + 1));
    assert_eq!(big("0x100000000000008000000000000000000").to_number(), 2f64.powi(128));
}

#[test]
fn signed_multiword_arithmetic_matches_wider_native_integers() {
    let sample = [i64::MIN, -4294967297, -1, 0, 1, 7, 4294967295, i64::MAX];
    for a in sample {
        for b in sample {
            let (x, y) = (BigInt::from(a), BigInt::from(b));
            let (a, b) = (i128::from(a), i128::from(b));
            assert_eq!(x.compare(&y, poll).unwrap(), a.cmp(&b));
            assert_eq!(x.add(&y, poll).unwrap(), Some(big(&(a + b).to_string())));
            assert_eq!(x.subtract(&y, poll).unwrap(), Some(big(&(a - b).to_string())));
            assert_eq!(x.multiply(&y, poll).unwrap(), Some(big(&(a * b).to_string())));
            let expected = (b != 0).then(|| (big(&(a / b).to_string()), big(&(a % b).to_string())));
            assert_eq!(x.div_rem(&y, poll).unwrap(), expected);
        }
    }
}

#[test]
fn cancellation_reaches_inner_loops() {
    let mut remaining = 50;
    let mut stop = || {
        if remaining == 0 {
            return Err("stop");
        }
        remaining -= 1;
        Ok(())
    };
    let n = big(&"9".repeat(200));
    assert_eq!(n.multiply(&n, &mut stop), Err("stop"));
    assert_eq!(n.to_radix(10, &mut stop), Err("stop"));
    assert_eq!(n.div_rem(&n, &mut stop), Err("stop"));
    assert_eq!(string_to_number(&utf16(" 0"), &mut stop), Err("stop"));
    assert_eq!(BigInt::parse(&utf16("1"), &mut stop), Err("stop"));
}

#[test]
fn signed_bitwise_operations_extend_across_words() {
    let sample = [
        i128::MIN, -(1 << 96), -4294967297, -4294967296, -2, -1, 0, 1, 2,
        4294967295, 4294967296, (1 << 96) + 1, i128::MAX,
    ];
    for a in sample {
        let x = big(&a.to_string());
        assert_eq!(x.bitwise_not(poll).unwrap(), Some(big(&(!a).to_string())));
        for b in sample {
            let y = big(&b.to_string());
            assert_eq!(x.bitwise_and(&y, poll).unwrap(), Some(big(&(a & b).to_string())));
            assert_eq!(x.bitwise_or(&y, poll).unwrap(), Some(big(&(a | b).to_string())));
            assert_eq!(x.bitwise_xor(&y, poll).unwrap(), Some(big(&(a ^ b).to_string())));
        }
    }
    let max = big(&format!("0x{}", "f".repeat(64)));
    let power = big(&format!("0x1{}", "0".repeat(64)));
    let negative = BigInt::default().subtract(&power, poll).unwrap();
    assert_eq!(max.bitwise_xor(&big("-1"), poll).unwrap(), negative);
    assert_eq!(max.bitwise_not(poll).unwrap(), negative);
}

#[test]
fn shifts_reverse_with_negative_counts_and_round_toward_minus_infinity() {
    for a in [i64::MIN, -4294967297, -4294967296, -5, -1, 0, 1, 5, i64::MAX] {
        let x = BigInt::from(a);
        for n in [0, 1, 15, 31, 32, 33, 63, 64] {
            let count = BigInt::from(n);
            let reverse = BigInt::from(-n);
            let left = Some(big(&(i128::from(a) << n).to_string()));
            let right = Some(big(&(i128::from(a) >> n).to_string()));
            assert_eq!(x.left_shift(&count, poll).unwrap(), left);
            assert_eq!(x.right_shift(&reverse, poll).unwrap(), left);
            assert_eq!(x.right_shift(&count, poll).unwrap(), right);
            assert_eq!(x.left_shift(&reverse, poll).unwrap(), right);
        }
    }
    assert_eq!(big("-18446744073709551615").right_shift(&big("32"), poll).unwrap(), Some(big("-4294967296")));
    let huge = big("18446744073709551616");
    let reverse = big("-18446744073709551616");
    for x in [big("-7"), big("12")] {
        let saturated = Some(BigInt::from(if x.is_negative() { -1 } else { 0 }));
        assert_eq!(x.right_shift(&huge, poll).unwrap(), saturated);
        assert_eq!(x.left_shift(&reverse, poll).unwrap(), saturated);
        assert_eq!(x.left_shift(&huge, poll).unwrap(), None);
        assert_eq!(x.right_shift(&reverse, poll).unwrap(), None);
    }
    assert_eq!(big("0").left_shift(&huge, poll).unwrap(), Some(big("0")));
    assert_eq!(big("1").left_shift(&big("1073741760"), poll).unwrap(), None);
    assert_eq!(big("3").left_shift(&big("1073741759"), poll).unwrap(), None);
}

#[test]
fn powers_handle_special_bases_before_the_exponent_limit() {
    for base in -5..=5 {
        for exponent in 0..=27 {
            let expected = i128::from(base).pow(exponent);
            let actual = BigInt::from(base).exponentiate(&BigInt::from(i64::from(exponent)), poll).unwrap();
            assert_eq!(actual, Some(big(&expected.to_string())));
        }
        assert_eq!(BigInt::from(base).exponentiate(&big("-1"), poll).unwrap(), None);
    }
    let even = big("18446744073709551616");
    let odd = big("18446744073709551617");
    assert_eq!(big("-1").exponentiate(&even, poll).unwrap(), Some(big("1")));
    assert_eq!(big("-1").exponentiate(&odd, poll).unwrap(), Some(big("-1")));
    assert_eq!(big("0").exponentiate(&odd, poll).unwrap(), Some(big("0")));
    assert_eq!(big("1").exponentiate(&odd, poll).unwrap(), Some(big("1")));
    assert_eq!(big("-3").exponentiate(&even, poll).unwrap(), None);
    assert_eq!(big("2").exponentiate(&big("1073741760"), poll).unwrap(), None);
    assert_eq!(big("-4").exponentiate(&big("536870880"), poll).unwrap(), None);
    assert_eq!(big("10").exponentiate(&big("101"), poll).unwrap(), Some(big(&format!("1{}", "0".repeat(101)))));
}

#[test]
fn number_comparison_preserves_fractional_and_low_integer_bits() {
    use std::cmp::Ordering::{Equal, Greater, Less};

    for (x, y, expected) in [
        ("0", -0.0, Equal), ("0", f64::from_bits(1), Less), ("0", -f64::from_bits(1), Greater),
        ("1", 1.25, Less), ("-1", -1.25, Greater), ("-2", -1.25, Less),
        ("9007199254740993", 9007199254740992.0, Greater),
        ("9007199254740995", 9007199254740996.0, Less),
        ("-9007199254740993", -9007199254740992.0, Less),
        ("-9007199254740993", -0.0, Less),
        ("18446744073709551615", 2.0f64.powi(64), Less),
        ("18446744073709551616", 2.0f64.powi(64), Equal),
        ("18446744073709551617", 2.0f64.powi(64), Greater),
    ] {
        assert_eq!(big(x).compare_number(y, poll).unwrap(), Some(expected), "{x} cmp {y}");
    }
    let twice_max = big(&format!("0x1fffffffffffff{}", "0".repeat(243)));
    let half_max = f64::MAX / 2.0;
    let exact = twice_max.right_shift(&big("1"), poll).unwrap().unwrap();
    assert_eq!(exact.compare_number(f64::MAX, poll).unwrap(), Some(Equal));
    assert_eq!(exact.compare_number(half_max, poll).unwrap(), Some(Greater));
    assert_eq!(twice_max.compare_number(f64::MAX, poll).unwrap(), Some(Greater));
    for x in [big("0"), big("-1"), twice_max] {
        assert_eq!(x.compare_number(f64::NAN, poll).unwrap(), None);
        assert_eq!(x.compare_number(f64::INFINITY, poll).unwrap(), Some(Less));
        assert_eq!(x.compare_number(f64::NEG_INFINITY, poll).unwrap(), Some(Greater));
    }
}

#[test]
fn bigint_operator_loops_propagate_cancellation() {
    fn stop() -> impl FnMut() -> Result<(), &'static str> {
        let mut calls = 0;
        move || {
            calls += 1;
            if calls == 3 { Err("cancelled") } else { Ok(()) }
        }
    }

    let x = big("0x100000000000000000000000000000000");
    let y = big("-340282366920938463463374607431768211457");
    assert_eq!(x.compare_number(2.0f64.powi(128), stop()), Err("cancelled"));
    assert_eq!(x.bitwise_and(&y, stop()), Err("cancelled"));
    assert_eq!(x.bitwise_or(&y, stop()), Err("cancelled"));
    assert_eq!(x.bitwise_xor(&y, stop()), Err("cancelled"));
    assert_eq!(x.bitwise_not(stop()), Err("cancelled"));
    assert_eq!(x.left_shift(&big("100"), stop()), Err("cancelled"));
    assert_eq!(y.right_shift(&big("1"), stop()), Err("cancelled"));
    assert_eq!(x.exponentiate(&big("30"), stop()), Err("cancelled"));
    assert_eq!(big("2").exponentiate(&big("1073741759"), || Err("cancelled")), Err("cancelled"));
}
