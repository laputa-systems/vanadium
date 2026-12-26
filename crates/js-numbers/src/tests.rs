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
