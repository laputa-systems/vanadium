use web_dom::Error::{Limit, Unsupported};
use web_dom::{Error, Result};

use super::{Distance, LengthKind, SpecifiedLength};

const INVALID: Error = Unsupported("CSS length");
const MAX_TERMS: usize = 128;
const MAX_DEPTH: usize = 32;
const MAX_COMPONENT: f64 = 1_000_000.0;

enum Value {
    Number(f64),
    Dimension { distance: Distance, percent: Option<f64> },
}

impl Value {
    fn literal(token: &str) -> Result<Self> {
        let number = token.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
        let unit = &token[number.len()..];
        if number.ends_with('.') || number.contains(".e") {
            return Err(INVALID);
        }
        let n = number.parse::<f64>().map_err(|_| INVALID)?;
        if !n.is_finite() {
            return Err(INVALID);
        }
        let scale = match unit {
            "" => return Ok(Self::Number(n)),
            "%" => return Ok(Self::Dimension { distance: Distance::default(), percent: Some(n) }),
            "px" => 1.0,
            "in" => 96.0,
            "cm" => 96.0 / 2.54,
            "mm" => 96.0 / 25.4,
            "q" => 96.0 / 101.6,
            "pt" => 96.0 / 72.0,
            "pc" => 16.0,
            "em" | "rem" => super::DEFAULT_FONT_SIZE,
            _ => {
                let axis = match unit.strip_prefix(['s', 'l', 'd']).unwrap_or(unit) {
                    "vw" | "vi" => 0,
                    "vh" | "vb" => 1,
                    "vmin" => 2,
                    "vmax" => 3,
                    _ => return Err(INVALID),
                };
                let mut distance = Distance::default();
                distance.viewport[axis] = n;
                return Ok(Self::Dimension { distance, percent: None });
            }
        };
        Ok(Self::Dimension { distance: Distance::px(n * scale), percent: None })
    }

    fn add(self, rhs: Self) -> Result<Self> {
        match (self, rhs) {
            (Self::Number(a), Self::Number(b)) => Ok(Self::Number(a + b)),
            (Self::Dimension { distance: a, percent: p }, Self::Dimension { distance: b, percent: q }) => {
                let percent = match (p, q) {
                    (Some(x), Some(y)) => Some(x + y),
                    _ => p.or(q),
                };
                let distance = Distance {
                    px: a.px + b.px,
                    viewport: std::array::from_fn(|i| a.viewport[i] + b.viewport[i]),
                };
                Ok(Self::Dimension { distance, percent })
            }
            _ => Err(INVALID),
        }
    }

    fn scaled(self, apply: impl Fn(f64) -> f64) -> Self {
        match self {
            Self::Number(n) => Self::Number(apply(n)),
            Self::Dimension { distance, percent } => Self::Dimension {
                distance: Distance { px: apply(distance.px), viewport: distance.viewport.map(&apply) },
                percent: percent.map(apply),
            },
        }
    }

    fn multiply(self, rhs: Self) -> Result<Self> {
        match (self, rhs) {
            (Self::Number(n), value) | (value, Self::Number(n)) => Ok(value.scaled(|v| v * n)),
            _ => Err(INVALID),
        }
    }

    fn divide(self, rhs: Self) -> Result<Self> {
        match (self, rhs) {
            (value, Self::Number(n)) if n != 0.0 && n.is_finite() => Ok(value.scaled(|v| v / n)),
            (Self::Dimension { distance: a, percent: None }, Self::Dimension { distance: b, percent: None })
                if a.viewport == [0.; 4] && b.viewport == [0.; 4] && b.px != 0.0 && b.px.is_finite() => {
                    Ok(Self::Number(a.px / b.px))
                }
            _ => Err(Unsupported("nonlinear or non-finite CSS division")),
        }
    }
}

pub(super) fn parse(text: &str, kind: LengthKind) -> Result<SpecifiedLength> {
    let math = text.starts_with("calc(");
    let value = if math {
        let mut parser = Parser { rest: text, terms: MAX_TERMS };
        let value = parser.factor(0)?;
        if !parser.rest.is_empty() {
            return Err(INVALID);
        }
        value
    } else {
        Value::literal(text)?
    };
    let nonnegative = !matches!(kind, LengthKind::Margin);
    let (distance, percent) = match value {
        Value::Number(0.0) if !math => return Ok(SpecifiedLength::Length(Distance::default())),
        Value::Number(_) => return Err(INVALID),
        Value::Dimension { distance, percent } => (distance, percent),
    };
    for n in distance.viewport.into_iter().chain([distance.px]).chain(percent) {
        if !n.is_finite() || n.abs() > MAX_COMPONENT || (!math && nonnegative && n < 0.) {
            return Err(INVALID);
        }
    }
    Ok(match percent {
        Some(percent) if math => SpecifiedLength::Calc { distance, percent },
        Some(p) => SpecifiedLength::Percent(p),
        None => SpecifiedLength::Length(distance),
    })
}

struct Parser<'a> {
    rest: &'a str,
    terms: usize,
}

impl Parser<'_> {
    fn sum(&mut self, depth: usize) -> Result<Value> {
        let mut value = self.product(depth)?;
        loop {
            let trimmed = self.rest.trim_ascii_start();
            let Some(sign @ (b'+' | b'-')) = trimmed.as_bytes().first().copied() else { return Ok(value) };
            if trimmed.len() == self.rest.len() || !trimmed.as_bytes().get(1).is_some_and(u8::is_ascii_whitespace) {
                return Err(INVALID);
            }
            self.rest = &trimmed[1..];
            let rhs = self.product(depth)?;
            value = value.add(if sign == b'-' { rhs.scaled(|v| -v) } else { rhs })?;
        }
    }

    fn product(&mut self, depth: usize) -> Result<Value> {
        let mut value = self.factor(depth)?;
        loop {
            let trimmed = self.rest.trim_ascii_start();
            if let Some(rest) = trimmed.strip_prefix('*') {
                self.rest = rest;
                value = value.multiply(self.factor(depth)?)?;
            } else if let Some(rest) = trimmed.strip_prefix('/') {
                self.rest = rest;
                value = value.divide(self.factor(depth)?)?;
            } else {
                return Ok(value);
            }
        }
    }

    fn factor(&mut self, depth: usize) -> Result<Value> {
        let text = self.rest.trim_ascii_start();
        if let Some(body) = text.strip_prefix("calc(").or_else(|| text.strip_prefix('(')) {
            if depth >= MAX_DEPTH {
                return Err(Limit);
            }
            self.rest = body;
            let value = self.sum(depth + 1)?;
            self.rest = self.rest.trim_ascii_start().strip_prefix(')').ok_or(INVALID)?;
            return Ok(value);
        }
        self.terms = self.terms.checked_sub(1).ok_or(Limit)?;
        let end = text.find(|c: char| c.is_ascii_whitespace() || matches!(c, '*' | '/' | ')' | '(')).unwrap_or(text.len());
        let (token, rest) = text.split_at(end);
        self.rest = rest;
        Value::literal(token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Length, TEST_VIEWPORT, Viewport};
    use crate::values;

    fn length(text: &str, kind: LengthKind) -> Result<Length> {
        Ok(values::length(text, kind)?.compute(TEST_VIEWPORT, kind))
    }

    #[test]
    fn viewport_units_recompute_for_each_orientation() -> Result<()> {
        let portrait = Viewport { width: 300, height: 900 };
        for prefix in ["", "s", "l", "d"] {
            for (axis, wide, tall) in [
                ("vw", 100., 37.5), ("vi", 100., 37.5), ("vh", 75., 112.5),
                ("vb", 75., 112.5), ("vmin", 75., 37.5), ("vmax", 100., 112.5),
            ] {
                let text = format!("12.5{prefix}{axis}");
                let parsed = values::length(&text, LengthKind::Size)?;
                assert_eq!(parsed.compute(TEST_VIEWPORT, LengthKind::Size), Length::Px(wide), "{text}");
                assert_eq!(parsed.compute(portrait, LengthKind::Size), Length::Px(tall), "{text}");
            }
        }
        Ok(())
    }

    #[test]
    fn mixed_font_viewport_and_percentage_math_defers_the_range_check() -> Result<()> {
        for (text, px) in [
            ("1em", 16.), ("0rem", 0.), ("20vh", 120.), ("calc(1px + 20em)", 321.),
            ("calc(1rem / 2 + 2 * (3vw - 1vh))", 44.), ("calc(1vmin - 1vmax)", 0.),
        ] {
            assert_eq!(length(text, LengthKind::Size)?, Length::Px(px), "{text}");
        }
        let mixed = length("calc(50% + .5em - 10vw)", LengthKind::Padding)?;
        assert_eq!(mixed.resolve(None), None);
        assert_eq!(mixed.resolve(Some(100.)), Some(0.));
        assert_eq!(mixed.resolve(Some(200.)), Some(28.));
        let margin = length("calc(1vmin - 1vmax)", LengthKind::Margin)?;
        assert_eq!(margin, Length::Px(-2.));
        assert_eq!(length("calc(3vh + 0%)", LengthKind::Size)?.resolve(None), None);
        Ok(())
    }

    #[test]
    fn absolute_units_share_the_css_pixel_scale() {
        for text in ["96px", "2.54cm", "25.4mm", "101.6q", "1in", "6pc", "72pt", "9.6e1px"] {
            assert_eq!(length(text, LengthKind::Size), Ok(Length::Px(96.0)), "{text}");
        }
        assert_eq!(length("-1.5pc", LengthKind::Margin), Ok(Length::Px(-24.0)));
        assert_eq!(length("+0", LengthKind::Size), Ok(Length::Px(0.0)));
        assert_eq!(length("-0.0", LengthKind::Padding), Ok(Length::Px(0.0)));
    }

    #[test]
    fn indefinite_height_keeps_even_a_cancelled_percentage_dependency() -> Result<()> {
        for (text, height) in [
            ("calc(50%)", 50.0), ("calc(25px + 50%)", 75.0),
            ("calc(150% / 2 - 30px)", 45.0), ("calc(40px + 10% - 20% / 2)", 40.0),
            ("calc(40px - 10%)", 30.0), ("calc(50px + 0%)", 50.0),
            ("calc(40px + 0 * 50%)", 40.0),
        ] {
            let value = length(text, LengthKind::Size)?;
            assert_eq!(value.resolve(Some(100.0)), Some(height), "{text}");
            assert_eq!(value.resolve(None), None, "{text}");
        }
        assert_eq!(length("calc(50px)", LengthKind::Size)?.resolve(None), Some(50.0));
        Ok(())
    }

    #[test]
    fn clamp_only_the_final_value_for_the_property() -> Result<()> {
        for kind in [LengthKind::Size, LengthKind::Padding] {
            assert_eq!(length("-1px", kind), Err(INVALID));
            assert_eq!(length("calc(-1px)", kind)?.resolve(None), Some(0.0));
            let value = length("calc(10% - 40px)", kind)?;
            assert_eq!(value.resolve(Some(200.0)), Some(0.0));
            assert_eq!(value.resolve(Some(600.0)), Some(20.0));
            assert_eq!(length("calc(50px + calc(-40px))", kind)?.resolve(None), Some(10.0));
        }
        let margin = length("calc(10% - 40px)", LengthKind::Margin)?;
        assert_eq!(margin.resolve(Some(200.0)), Some(-20.0));
        assert_eq!(margin.resolve(Some(600.0)), Some(20.0));
        Ok(())
    }

    #[test]
    fn nested_arithmetic_observes_types_precedence_and_associativity() -> Result<()> {
        for (text, expected) in [
            ("calc(calc(100%))", 200.0),
            ("calc((2 + 1) * (20% - 2px) / calc(2 * 3))", 19.0),
            ("calc(3px + 2*4px)", 11.0),
            ("calc(24px/3/2)", 4.0),
            ("calc(14px - 3px - 4px)", 7.0),
            ("calc(1px - -2px + +3px)", 6.0),
            ("calc(1in / 12pt * 2px)", 12.0),
            ("calc(1e-2in * 100)", 96.0),
            ("calc(10px\n+\t2px)", 12.0),
        ] {
            assert_eq!(length(text, LengthKind::Size)?.resolve(Some(200.0)), Some(expected), "{text}");
        }
        Ok(())
    }

    #[test]
    fn reject_malformed_or_unsupported_lengths() {
        for text in [
            "1.px", "1.e2px", "1 px", "1e+px", "px", "1", "1ex", "0ch", "20lh", "1rex",
            "2cap", "1ic", "10rlh", "1dpx", "3ssvw", "3vmaxx", "1e999vh", "1e7vw", "-1vi",
            "calc()", "calc(7px * up)", "calc([])", "calc(0)", "calc(0 + 5px)",
            "calc(2px*3px)", "calc(4px / 0)", "calc(4px / (1 - 1))", "calc(1 / 2px)",
            "calc(5px +2px)", "calc(5px+ 2px)", "calc(5px-2px)", "calc(5px -2px)",
            "calc(+ 2px)", "calc(-(2px))", "calc(5px 2px)", "calc(1px + )",
            "calc(1px))", "calc(1px)px", "calc(1px + (2px)", "calc(10px + auto)",
            "calc(1px * 1e9999)", "calc(1px / 1e-320)", "calc(1e6px + 1px)",
            "calc(1px + 20rch)", "calc(1px / 30% * 20px)", "calc(1px + 2s)",
            "calc(2vw * 3vh)", "calc(1vw / 2vh * 3px)", "calc(1e6vmax + 1vmax)",
        ] {
            assert!(matches!(length(text, LengthKind::Size), Err(Unsupported(_))), "{text}");
        }
    }

    #[test]
    fn depth_and_term_limits_are_independent() {
        let nested = |n| format!("{}1px{}", "calc(".repeat(n), ")".repeat(n));
        let sum = |n: usize| format!("calc({}1px)", "1px + ".repeat(n - 1));
        assert_eq!(length(&nested(MAX_DEPTH), LengthKind::Size), Ok(Length::Px(1.0)));
        assert_eq!(length(&nested(MAX_DEPTH + 1), LengthKind::Size), Err(Limit));
        assert_eq!(length(&sum(MAX_TERMS), LengthKind::Size), Ok(Length::Px(MAX_TERMS as f64)));
        assert_eq!(length(&sum(MAX_TERMS + 1), LengthKind::Size), Err(Limit));
    }
}
