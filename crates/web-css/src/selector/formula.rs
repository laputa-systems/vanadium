use web_dom::Error::{Limit, Unsupported};

use super::{Invalid, Parsed};
use crate::syntax;

/// An+B uses a non-negative n.
/// Widen before subtracting so negative offsets and the most negative
/// supported coefficient remain ordinary arithmetic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Formula { a: i32, b: i32 }

impl Formula {
    pub(super) const FIRST: Self = Self { a: 0, b: 1 };

    pub(super) fn parse(source: &str) -> Parsed<Self> {
        if source.len() > 128 { return Err(Limit.into()); }
        // An+B permits separate signs in its offset, but the coefficient
        // and 'n' must be in a single dimension token.
        let separated;
        let source = if source.contains(syntax::BOUNDARY) {
            separated = source.replace(syntax::BOUNDARY, " ");
            &separated
        } else { source };
        if source.split_ascii_whitespace().skip(1).any(|word| word.get(..2).is_some_and(|s| s.eq_ignore_ascii_case("of"))) {
            return Err(Unsupported("CSS filtered sibling position").into());
        }
        let integer_error = |error: std::num::ParseIntError| match error.kind() {
            std::num::IntErrorKind::PosOverflow | std::num::IntErrorKind::NegOverflow => {
                Unsupported("CSS An+B coefficient").into()
            }
            _ => Invalid,
        };
        let text = source.trim_ascii();
        if text.eq_ignore_ascii_case("even") { return Ok(Self { a: 2, b: 0 }); }
        if text.eq_ignore_ascii_case("odd") { return Ok(Self { a: 2, b: 1 }); }
        let Some((prefix, tail)) = text.split_once(['n', 'N']) else {
            return Ok(Self { a: 0, b: text.parse().map_err(integer_error)? });
        };
        let a = match prefix {
            "" | "+" => 1,
            "-" => -1,
            _ => prefix.parse().map_err(integer_error)?,
        };
        let tail = tail.trim_ascii_start();
        if tail.is_empty() { return Ok(Self { a, b: 0 }); }
        let sign = match tail.as_bytes()[0] {
            b'+' => 1,
            b'-' => -1,
            _ => return Err(Invalid),
        };
        let digits = tail[1..].trim_ascii_start();
        if !digits.bytes().all(|b| b.is_ascii_digit()) { return Err(Invalid); }
        let magnitude = digits.parse::<i64>().map_err(integer_error)?;
        Ok(Self { a, b: i32::try_from(sign * magnitude).map_err(|_| Unsupported("CSS An+B coefficient"))? })
    }

    pub(super) fn matches(self, position: usize) -> bool {
        let offset = position as i64 - i64::from(self.b);
        let step = i64::from(self.a);
        offset == 0 || (step != 0 && offset % step == 0 && offset / step > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nth_progressions_start_at_zero_and_can_run_backwards() {
        for (expression, expected) in [
            ("odd", &[1, 3, 5][..]), ("EVEN", &[2, 4, 6]), ("+3", &[3]), ("0", &[]),
            (" -n + 3 ", &[1, 2, 3]), ("-2N+5", &[1, 3, 5]), ("3n - 2", &[1, 4]),
            ("0n+4", &[4]), ("+n", &[1, 2, 3, 4, 5, 6]), ("-2147483648n+1", &[1]),
        ] {
            let formula = Formula::parse(expression).unwrap();
            for i in 1..=6 {
                assert_eq!(formula.matches(i), expected.contains(&i), "{expression} at {i}");
            }
        }
    }

    #[test]
    fn token_boundaries_distinguish_coefficients_and_signed_offsets() -> Parsed<()> {
        for (source, expected) in [
            ("+/**/n", "n"), ("n/**/+1", "n + 1"), ("2n/**/-1", "2n - 1"),
            ("-2n/**/+/**/5", "-2n + 5"), ("n-/**/2", "n - 2"),
        ] {
            let text = syntax::selector_source(source)?;
            assert_eq!(Formula::parse(&text)?, Formula::parse(expected)?, "{source}");
        }
        for source in ["2/**/n", "+/**/1", "1/**/2n", "-/**/n", "ev/**/en", "2n+1/**/2"] {
            let text = syntax::selector_source(source)?;
            assert_eq!(Formula::parse(&text), Err(Invalid), "{source}");
        }
        Ok(())
    }
}
