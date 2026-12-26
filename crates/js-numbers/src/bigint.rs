//! Partial port of V8 src/bigint/bigint-inl.h: signed addition, subtraction and schoolbook multiplication
//! Partial port of V8 src/bigint/fromstring.cc: classic accumulation only
//! Partial port of V8 src/bigint/tostring.cc: successive single-digit division only

use std::cmp::Ordering;

use crate::text;

const MAX_BITS: usize = (1 << 30) - 64;

/// An immutable integer with the x86-64 V8 magnitude limit. Zero is always positive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BigInt {
    negative: bool,
    words: Vec<u32>,
}

impl From<i64> for BigInt {
    fn from(x: i64) -> Self {
        let magnitude = x.unsigned_abs();
        let words = match magnitude {
            0 => Vec::new(),
            1..=0xffff_ffff => vec![magnitude as u32],
            _ => vec![magnitude as u32, (magnitude >> 32) as u32],
        };
        Self { negative: x < 0, words }
    }
}

impl BigInt {
    /// Parses StringToBigInt. Invalid or oversized text returns None.
    ///
    /// # Errors
    /// Propagates a stop from the caller.
    pub fn parse<E>(text: &[u16], mut poll: impl FnMut() -> Result<(), E>) -> Result<Option<Self>, E> {
        let text = text::trim(text, &mut poll)?;
        let mut result = Self::default();
        if text.is_empty() {
            return Ok(Some(result));
        }
        let (negative, digits, radix) = match text::prefix(text) {
            Some(radix) => (false, &text[2..], radix),
            None => {
                let (negative, digits) = text::sign(text);
                (negative, digits, 10)
            }
        };
        if digits.is_empty() {
            return Ok(None);
        }
        let mut part = 0;
        let mut factor = 1u32;
        for &c in digits {
            poll()?;
            let Some(d) = text::digit(c, radix) else { return Ok(None) };
            if factor > u32::MAX / radix {
                result.mul_add(factor, part, &mut poll)?;
                if result.bit_len() > MAX_BITS {
                    return Ok(None);
                }
                factor = 1;
                part = 0;
            }
            factor *= radix;
            part = part * radix + d;
        }
        result.mul_add(factor, part, &mut poll)?;
        result.negative = negative && !result.is_zero();
        Ok((result.bit_len() <= MAX_BITS).then_some(result))
    }

    pub(crate) fn mul_add<E>(&mut self, factor: u32, part: u32, poll: &mut impl FnMut() -> Result<(), E>) -> Result<(), E> {
        let mut carry = u64::from(part);
        for word in &mut self.words {
            poll()?;
            carry += u64::from(*word) * u64::from(factor);
            *word = carry as u32;
            carry >>= 32;
        }
        if carry != 0 {
            self.words.push(carry as u32);
        }
        Ok(())
    }

    pub fn is_negative(&self) -> bool {
        self.negative
    }

    pub fn is_zero(&self) -> bool {
        self.words.is_empty()
    }

    pub fn bit_len(&self) -> usize {
        self.words.last().map_or(0, |w| self.words.len() * 32 - w.leading_zeros() as usize)
    }

    /// Converts to binary64, rounding once to nearest with ties to even.
    pub fn to_number(&self) -> f64 {
        let n = self.words.len();
        let magnitude = if n > 32 {
            f64::INFINITY
        } else {
            let skip = n.saturating_sub(3);
            let mut high = 0u128;
            for &word in self.words[skip..].iter().rev() {
                high = (high << 32) | u128::from(word);
            }
            if self.words[..skip].iter().any(|&w| w != 0) {
                high |= 1;
            }
            high as f64 * f64::from_bits((1023 + skip as u64 * 32) << 52)
        };
        if self.negative { -magnitude } else { magnitude }
    }

    fn normalize<E>(&mut self, poll: &mut impl FnMut() -> Result<(), E>) -> Result<(), E> {
        while self.words.last() == Some(&0) {
            poll()?;
            self.words.pop();
        }
        if self.is_zero() {
            self.negative = false;
        }
        Ok(())
    }

    /// Returns digits in bases 2 through 36, or None for an invalid radix or oversized string.
    ///
    /// # Errors
    /// Propagates a stop from the caller.
    pub fn to_radix<E>(&self, radix: u32, mut poll: impl FnMut() -> Result<(), E>) -> Result<Option<String>, E> {
        if !(2..=36).contains(&radix) {
            return Ok(None);
        }
        if self.is_zero() {
            return Ok(Some("0".into()));
        }
        poll()?;
        let mut magnitude = self.clone();
        let mut digits = Vec::new();
        while !magnitude.is_zero() {
            if digits.len() >= (1 << 29) - 24 - usize::from(self.negative) {
                return Ok(None);
            }
            let mut rem = 0u64;
            for word in magnitude.words.iter_mut().rev() {
                poll()?;
                let dividend = (rem << 32) | u64::from(*word);
                *word = (dividend / u64::from(radix)) as u32;
                rem = dividend % u64::from(radix);
            }
            magnitude.normalize(&mut poll)?;
            digits.push(text::DIGITS[rem as usize]);
        }
        if self.negative {
            digits.push(b'-');
        }
        digits.reverse();
        Ok(String::from_utf8(digits).ok())
    }

    fn compare_abs<E>(&self, rhs: &Self, poll: &mut impl FnMut() -> Result<(), E>) -> Result<Ordering, E> {
        let order = self.words.len().cmp(&rhs.words.len());
        if order != Ordering::Equal {
            return Ok(order);
        }
        for (a, b) in self.words.iter().zip(&rhs.words).rev() {
            poll()?;
            if a != b {
                return Ok(a.cmp(b));
            }
        }
        Ok(Ordering::Equal)
    }

    /// # Errors
    /// Propagates a stop from the caller.
    pub fn compare<E>(&self, rhs: &Self, mut poll: impl FnMut() -> Result<(), E>) -> Result<Ordering, E> {
        if self.negative != rhs.negative {
            return Ok(rhs.negative.cmp(&self.negative));
        }
        let order = self.compare_abs(rhs, &mut poll)?;
        Ok(if self.negative { order.reverse() } else { order })
    }

    /// Returns None when the sum exceeds the magnitude limit.
    ///
    /// # Errors
    /// Propagates a stop from the caller.
    pub fn add<E>(&self, rhs: &Self, poll: impl FnMut() -> Result<(), E>) -> Result<Option<Self>, E> {
        self.combine(rhs, rhs.negative, poll)
    }

    /// Returns None when the difference exceeds the magnitude limit.
    ///
    /// # Errors
    /// Propagates a stop from the caller.
    pub fn subtract<E>(&self, rhs: &Self, poll: impl FnMut() -> Result<(), E>) -> Result<Option<Self>, E> {
        self.combine(rhs, !rhs.negative, poll)
    }

    fn combine<E>(&self, rhs: &Self, negative: bool, mut poll: impl FnMut() -> Result<(), E>) -> Result<Option<Self>, E> {
        let (a, b, sign) = if self.compare_abs(rhs, &mut poll)? == Ordering::Less {
            (rhs, self, negative)
        } else {
            (self, rhs, self.negative)
        };
        let mut result = Self { negative: sign, words: Vec::with_capacity(a.words.len()) };
        let mut carry = 0i64;
        for (i, &word) in a.words.iter().enumerate() {
            poll()?;
            let other = i64::from(b.words.get(i).copied().unwrap_or(0));
            carry += i64::from(word) + if self.negative == negative { other } else { -other };
            result.words.push(carry as u32);
            carry >>= 32;
        }
        if carry != 0 {
            result.words.push(carry as u32);
        }
        result.normalize(&mut poll)?;
        Ok((result.bit_len() <= MAX_BITS).then_some(result))
    }

    /// Returns None when the product exceeds the magnitude limit.
    ///
    /// # Errors
    /// Propagates a stop from the caller.
    pub fn multiply<E>(&self, rhs: &Self, mut poll: impl FnMut() -> Result<(), E>) -> Result<Option<Self>, E> {
        if self.is_zero() || rhs.is_zero() {
            return Ok(Some(Self::default()));
        }
        if self.bit_len() + rhs.bit_len() > MAX_BITS + 1 {
            return Ok(None);
        }
        let mut words = vec![0; self.words.len() + rhs.words.len()];
        for (i, &a) in self.words.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in rhs.words.iter().enumerate() {
                poll()?;
                carry += u64::from(a) * u64::from(b) + u64::from(words[i + j]);
                words[i + j] = carry as u32;
                carry >>= 32;
            }
            words[i + rhs.words.len()] = carry as u32;
        }
        let mut result = Self { negative: self.negative != rhs.negative, words };
        result.normalize(&mut poll)?;
        Ok((result.bit_len() <= MAX_BITS).then_some(result))
    }

    /// Truncates toward zero. The remainder has the dividend's sign. Division by zero returns None.
    ///
    /// # Errors
    /// Propagates a stop from the caller.
    pub fn div_rem<E>(&self, rhs: &Self, mut poll: impl FnMut() -> Result<(), E>) -> Result<Option<(Self, Self)>, E> {
        if rhs.is_zero() {
            return Ok(None);
        }
        let mut remainder = Self::default();
        let mut quotient = Self { negative: self.negative != rhs.negative, words: vec![0; self.words.len()] };
        for i in (0..self.bit_len()).rev() {
            poll()?;
            remainder.mul_add(2, (self.words[i / 32] >> (i % 32)) & 1, &mut poll)?;
            if remainder.compare_abs(rhs, &mut poll)? != Ordering::Less {
                let mut borrow = 0i64;
                for (j, word) in remainder.words.iter_mut().enumerate() {
                    poll()?;
                    borrow += i64::from(*word) - i64::from(rhs.words.get(j).copied().unwrap_or(0));
                    *word = borrow as u32;
                    borrow >>= 32;
                }
                remainder.normalize(&mut poll)?;
                quotient.words[i / 32] |= 1 << (i % 32);
            }
        }
        quotient.normalize(&mut poll)?;
        remainder.negative = self.negative && !remainder.is_zero();
        Ok(Some((quotient, remainder)))
    }
}
