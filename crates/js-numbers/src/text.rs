//! Partial port of V8 src/numbers/conversions.cc: no heap integration, fixed or precision formatting

use crate::BigInt;

fn whitespace(c: u16) -> bool {
    matches!(c, 9..=13 | 32 | 160 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff)
}

pub(crate) fn trim<'a, E>(mut text: &'a [u16], poll: &mut impl FnMut() -> Result<(), E>) -> Result<&'a [u16], E> {
    while let [c, rest @ ..] = text && whitespace(*c) {
        poll()?;
        text = rest;
    }
    while let [rest @ .., c] = text && whitespace(*c) {
        poll()?;
        text = rest;
    }
    Ok(text)
}

pub(crate) fn sign(text: &[u16]) -> (bool, &[u16]) {
    match text {
        [45, rest @ ..] => (true, rest),
        [43, rest @ ..] => (false, rest),
        _ => (false, text),
    }
}

pub(crate) fn prefix(text: &[u16]) -> Option<u32> {
    match text {
        [48, 120 | 88, ..] => Some(16),
        [48, 111 | 79, ..] => Some(8),
        [48, 98 | 66, ..] => Some(2),
        _ => None,
    }
}

pub(crate) fn digit(c: u16, radix: u32) -> Option<u32> {
    char::from_u32(c.into())?.to_digit(radix)
}

/// Applies Number to the entire input, producing NaN for invalid text.
///
/// # Errors
/// Propagates a stop from the caller.
pub fn string_to_number<E>(text: &[u16], mut poll: impl FnMut() -> Result<(), E>) -> Result<f64, E> {
    let text = trim(text, &mut poll)?;
    if text.is_empty() {
        return Ok(0.0);
    }
    if let Some(radix) = prefix(text) {
        return integer(&text[2..], radix, true, poll);
    }
    decimal(text, true, poll)
}

/// Applies parseInt to the longest valid prefix, inferring the radix for zero.
///
/// # Errors
/// Propagates a stop from the caller.
pub fn parse_int<E>(text: &[u16], radix: i32, mut poll: impl FnMut() -> Result<(), E>) -> Result<f64, E> {
    let (negative, mut text) = sign(trim(text, &mut poll)?);
    let radix = match radix {
        0 | 16 if prefix(text) == Some(16) => {
            text = &text[2..];
            16
        }
        0 => 10,
        2..=36 => radix as u32,
        _ => return Ok(f64::NAN),
    };
    let value = integer(text, radix, false, poll)?;
    Ok(if negative { -value } else { value })
}

fn integer<E>(text: &[u16], radix: u32, strict: bool, mut poll: impl FnMut() -> Result<(), E>) -> Result<f64, E> {
    let mut n = BigInt::default();
    let mut any = false;
    for &c in text {
        poll()?;
        let Some(d) = digit(c, radix) else {
            if strict {
                return Ok(f64::NAN);
            }
            break;
        };
        any = true;
        if n.bit_len() <= 1024 {
            n.mul_add(radix, d, &mut poll)?;
        }
    }
    Ok(if any { n.to_number() } else { f64::NAN })
}

/// Applies parseFloat to the longest valid decimal or infinity prefix.
///
/// # Errors
/// Propagates a stop from the caller.
pub fn parse_float<E>(text: &[u16], mut poll: impl FnMut() -> Result<(), E>) -> Result<f64, E> {
    decimal(trim(text, &mut poll)?, false, poll)
}

fn decimal<E>(text: &[u16], strict: bool, mut poll: impl FnMut() -> Result<(), E>) -> Result<f64, E> {
    let (negative, mut rest) = sign(text);
    let factor = if negative { -1.0 } else { 1.0 };
    if rest.starts_with(&[73, 110, 102, 105, 110, 105, 116, 121]) && (!strict || rest.len() == 8) {
        return Ok(factor * f64::INFINITY);
    }

    let mut digits = String::new();
    let mut point = false;
    let mut any = false;
    let mut scale = 0i64;
    let mut sticky = false;
    while let [c, tail @ ..] = rest {
        poll()?;
        if *c == 46 && !point {
            point = true;
        } else if (48..=57).contains(c) {
            any = true;
            scale -= i64::from(point);
            // Every binary64 rounding midpoint has fewer than 800 significant decimal digits.
            if digits.len() == 800 {
                scale += 1;
                sticky |= *c != 48;
            } else if *c != 48 || !digits.is_empty() {
                digits.push(*c as u8 as char);
            }
        } else {
            break;
        }
        rest = tail;
    }
    if !any {
        return Ok(f64::NAN);
    }
    if let [69 | 101, tail @ ..] = rest {
        let (minus, mut exp) = sign(tail);
        let mut magnitude = 0i64;
        while let [c @ 48..=57, tail @ ..] = exp {
            poll()?;
            magnitude = magnitude.saturating_mul(10).saturating_add(i64::from(*c - 48));
            exp = tail;
            rest = tail;
        }
        scale = scale.saturating_add(if minus { -magnitude } else { magnitude });
    }
    if strict && !rest.is_empty() {
        return Ok(f64::NAN);
    }
    if digits.is_empty() {
        return Ok(factor * 0.0);
    }
    if sticky {
        digits.push('1');
        scale = scale.saturating_sub(1);
    }
    digits.push('e');
    digits.push_str(&scale.clamp(-2000, 2000).to_string());
    Ok(factor * digits.parse::<f64>().unwrap_or(f64::NAN))
}

pub(crate) const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// Formats the shortest decimal representation using ECMAScript exponent thresholds.
pub fn number_to_string(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x < 0.0 { "-Infinity" } else { "Infinity" }.into();
    }
    if x == f64::from(x as i32) {
        return (x as i32).to_string();
    }
    let abs = x.abs();
    let shortest = format!("{abs:e}");
    let precision = shortest.split('e').next().unwrap_or_default().len().saturating_sub(2);
    let even = format!("{abs:.precision$e}");
    let repr = if even.parse::<f64>() == Ok(abs) { even } else { shortest };
    let Some((significand, exponent)) = repr.split_once('e') else {
        return x.to_string();
    };
    let exp = exponent.parse::<i32>().unwrap_or_default();
    let sign = if x < 0.0 { "-" } else { "" };
    if !(-6..21).contains(&exp) {
        return format!("{sign}{significand}e{exp:+}");
    }
    let digits = significand.replace('.', "");
    if exp < 0 {
        return format!("{sign}0.{}{digits}", "0".repeat((-1 - exp) as usize));
    }
    let point = (exp + 1) as usize;
    if point >= digits.len() {
        format!("{sign}{digits}{}", "0".repeat(point - digits.len()))
    } else {
        format!("{sign}{}.{}", &digits[..point], &digits[point..])
    }
}

/// Formats a number in bases 2 through 36. Other bases return None.
pub fn number_to_radix(x: f64, radix: u32) -> Option<String> {
    if !(2..=36).contains(&radix) {
        return None;
    }
    if radix == 10 || x == 0.0 || !x.is_finite() {
        return Some(number_to_string(x));
    }
    let base = f64::from(radix);
    let value = x.abs();
    let mut integer = value.floor();
    let mut fraction = value - integer;
    let mut delta = ((value.next_up() - value) * 0.5).max(f64::from_bits(1));
    let mut tail = Vec::new();
    while fraction >= delta {
        fraction *= base;
        delta *= base;
        let digit = fraction as u32;
        tail.push(digit);
        fraction -= f64::from(digit);
        if (fraction > 0.5 || (fraction == 0.5 && digit % 2 == 1)) && fraction + delta > 1.0 {
            loop {
                match tail.pop() {
                    Some(d) if d + 1 < radix => {
                        tail.push(d + 1);
                        break;
                    }
                    Some(_) => continue,
                    None => {
                        integer += 1.0;
                        break;
                    }
                }
            }
            break;
        }
    }
    let mut head = Vec::new();
    while integer / base >= 9007199254740992.0 {
        integer /= base;
        head.push('0');
    }
    loop {
        let rem = integer % base;
        head.push(DIGITS[rem as usize] as char);
        integer = (integer - rem) / base;
        if integer == 0.0 {
            break;
        }
    }
    if x < 0.0 {
        head.push('-');
    }
    let mut result: String = head.into_iter().rev().collect();
    if !tail.is_empty() {
        result.push('.');
        result.extend(tail.into_iter().map(|d| DIGITS[d as usize] as char));
    }
    Some(result)
}
