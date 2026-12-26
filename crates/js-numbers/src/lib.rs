//! Partial port of V8 src/numbers/conversions-inl.h: no WebIDL or tagged conversions
//! Partial port of V8 src/numbers/ieee754.cc: uses platform pow, no legacy implementation
//!
//! Heap-independent ECMAScript numbers. Input text consists of UTF-16 code units.
//! Callers pass a stop check for work proportional to input length.
//!
//! ```
//! let units: Vec<_> = "0xff".encode_utf16().collect();
//! let n = js_numbers::string_to_number(&units, || Ok::<_, std::convert::Infallible>(()))?;
//! assert_eq!(js_numbers::number_to_string(n), "255");
//! # Ok::<_, std::convert::Infallible>(())
//! ```

mod bigint;
mod text;

#[doc(inline)]
pub use bigint::BigInt;
#[doc(inline)]
pub use text::{number_to_radix, number_to_string, parse_float, parse_int, string_to_number};

pub fn to_integer_or_infinity(x: f64) -> f64 {
    if x.is_nan() { 0.0 } else { x.trunc() + 0.0 }
}

pub fn to_uint32(x: f64) -> u32 {
    (x % 4294967296.0) as i64 as u32
}

pub fn to_int32(x: f64) -> i32 {
    to_uint32(x) as i32
}

pub fn to_uint8_clamp(x: f64) -> u8 {
    x.round_ties_even() as u8
}

pub fn round(x: f64) -> f64 {
    if x.fract() == -0.5 { x.ceil() } else { x.round() }
}

pub fn sign(x: f64) -> f64 {
    if x == 0.0 { x } else { x.signum() }
}

pub fn pow(base: f64, exponent: f64) -> f64 {
    if exponent.is_nan() || (exponent.is_infinite() && base.abs() == 1.0) {
        return f64::NAN;
    }
    if exponent == 0.0 {
        return 1.0;
    }
    if exponent == 2.0 {
        return base * base;
    }
    if exponent == 0.5 {
        return if base.is_infinite() { f64::INFINITY } else { (base + 0.0).sqrt() };
    }
    base.powf(exponent)
}

#[cfg(test)]
mod tests;
