//! Two-color sRGB interpolation from CSS Color 5.
//! https://drafts.csswg.org/css-color-5/#color-mix

use crate::Color;
use crate::values::{self, Distance, LengthKind, SpecifiedLength};
use web_dom::Error::{Limit, Unsupported};
use web_dom::{Error, Result};

const INVALID: Error = Unsupported("CSS color-mix");
const MAX_BYTES: usize = 16 << 10;
const MAX_DEPTH: usize = 16;
const MAX_MIXES: usize = 64;

// In premultiplied sRGB, every nested mix is a weighted sum of literals
// and one common unknown (the current color). Fold it at parse time so
// each cascade resolves in constant space and time.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Mix {
    literal: [f64; 4],
    current: f64,
    zero_sum: bool,
}

fn normalized(color: Color) -> [f64; 4] {
    color.0.map(|v| f64::from(v) / 255.)
}

fn premultiply([r, g, b, a]: [f64; 4]) -> [f64; 4] {
    [r * a, g * a, b * a, a]
}

impl Mix {
    pub(crate) fn parse(text: &str) -> Result<Self> {
        if text.len() > MAX_BYTES { return Err(Limit); }
        let mut remaining = MAX_MIXES;
        Self::expression(text, 0, &mut remaining)
    }

    // @supports can reject an out-of-range literal, but a gap such as an
    // unresolved var() must still prevent selection of either branch.
    pub(crate) fn invalid_weight(args: &str) -> bool {
        let Ok(pair) = stops(args) else { return false; };
        pair.iter().any(Stop::invalid_weight) && pair.iter().all(|stop| Self::parse(stop.color).is_ok())
    }

    fn expression(text: &str, depth: usize, remaining: &mut usize) -> Result<Self> {
        if text == "currentcolor" { return Ok(Self { current: 1., ..Self::default() }); }
        let Some(args) = text.strip_prefix("color-mix(") else {
            let channels = channels(text)?;
            return Ok(Self { literal: premultiply(channels), ..Self::default() });
        };
        if depth >= MAX_DEPTH { return Err(Limit); }
        *remaining = remaining.checked_sub(1).ok_or(Limit)?;
        let args = args.strip_suffix(')').ok_or(INVALID)?;
        let [left, right] = stops(args)?;
        if left.invalid_weight() || right.invalid_weight() { return Err(INVALID); }
        let a = Self::expression(left.color, depth + 1, remaining)?;
        let b = Self::expression(right.color, depth + 1, remaining)?;
        let (p, q) = match (left.percent, right.percent) {
            (None, None) => (50., 50.),
            (Some(p), None) => (p, 100. - p),
            (None, Some(q)) => (100. - q, q),
            (Some(p), Some(q)) => (p, q),
        };
        // Normalize above 100%. Below 100% the alpha multiplier cancels
        // normalization in premultiplied coordinates. At zero, preserve
        // the equally weighted hue for the transparent result alone.
        let sum = p + q;
        let (p, q) = if sum == 0. { (0.5, 0.5) } else { (p / sum.max(100.), q / sum.max(100.)) };
        let p = if a.zero_sum { 0. } else { p };
        let q = if b.zero_sum { 0. } else { q };
        let literal = std::array::from_fn(|i| a.literal[i] * p + b.literal[i] * q);
        if !literal.iter().all(|v| v.is_finite()) { return Err(Limit); }
        Ok(Self { literal, current: a.current * p + b.current * q, zero_sum: sum == 0. })
    }

    pub(crate) fn resolve(self, current: Color) -> Color {
        let input = premultiply(normalized(current));
        let [r, g, b, a] = std::array::from_fn(|i| self.literal[i] + self.current * input[i]);
        if a == 0. { return Color::default(); }
        Color([r / a, g / a, b / a, if self.zero_sum { 0. } else { a }].map(super::byte))
    }
}

fn channels(text: &str) -> Result<[f64; 4]> {
    let Some((name, tail)) = text.split_once('(') else { return super::parse(text).map(normalized); };
    let args = tail.strip_suffix(')').ok_or(INVALID)?;
    if args.contains("none") {
        // Missing channels must be carried from the other color before
        // interpolation. Treating them as numeric zero gives wrong results.
        return Err(Unsupported("missing CSS interpolation components"));
    }
    let mut channels = super::function(name, args).ok_or(INVALID)?;
    if !channels.iter().all(|v| v.is_finite()) { return Err(Limit); }
    if matches!(name, "rgb" | "rgba" | "hsl" | "hsla" | "hwb") {
        // Legacy sRGB colors have bounded channels and byte alpha in Hydrogen.
        channels = channels.map(|v| v.clamp(0., 1.));
        channels[3] = f64::from(super::byte(channels[3])) / 255.;
    }
    Ok(channels)
}

struct Stop<'a> {
    color: &'a str,
    percent: Option<f64>,
}

impl Stop<'_> {
    fn invalid_weight(&self) -> bool {
        self.percent.is_some_and(|n| !(0.0..=100.0).contains(&n))
    }
}

fn stops(args: &str) -> Result<[Stop<'_>; 2]> {
    let (space, text) = args.split_once(',').ok_or(INVALID)?;
    if !space.split_ascii_whitespace().eq(["in", "srgb"]) {
        return Err(Unsupported("CSS color-mix interpolation method"));
    }
    let mut separator = None;
    let mut depth = 0usize;
    for (i, c) in text.bytes().enumerate() {
        match c {
            b'(' => depth += 1,
            b')' => depth = depth.checked_sub(1).ok_or(INVALID)?,
            b',' if depth == 0 => {
                if separator.is_some() { return Err(Unsupported("CSS color-mix arity")); }
                separator = Some(i);
            }
            _ => {}
        }
    }
    if depth != 0 { return Err(INVALID); }
    let i = separator.ok_or(Unsupported("CSS color-mix arity"))?;
    Ok([stop(&text[..i])?, stop(&text[i + 1..])?])
}

fn stop(text: &str) -> Result<Stop<'_>> {
    let mut tokens = crate::edge_values(text);
    let first = tokens.next().ok_or(INVALID)?;
    let Some(second) = tokens.next() else { return Ok(Stop { color: first, percent: None }); };
    if tokens.next().is_some() { return Err(INVALID); }
    let (color, weight) = if first.ends_with('%') || first.starts_with("calc(") {
        (second, first)
    } else {
        (first, second)
    };
    let percent = if let Some(number) = weight.strip_suffix('%') {
        super::number(number).ok_or(INVALID)?
    } else {
        // Reuse the bounded math parser, excluding dimension tokens even
        // when their length terms would cancel out.
        if !weight.starts_with("calc(") || weight.split("calc(").any(|part|
            part.bytes().any(|b| b.is_ascii_alphabetic() && b != b'e')
        ) {
            return Err(INVALID);
        }
        match values::length(weight, LengthKind::Margin)? {
            SpecifiedLength::Calc { distance, percent } if distance == Distance::default() => percent.clamp(0., 100.),
            _ => return Err(INVALID),
        }
    };
    Ok(Stop { color, percent: Some(percent) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(args: &str, expected: [u8; 4]) {
        let input = format!("color-mix(in srgb,{args})");
        let current = Color([0,128,0,255]);
        assert_eq!(Mix::parse(&input).map(|mix| mix.resolve(current)), Ok(Color(expected)), "{input}");
    }

    #[test]
    fn hydrogen_weights_and_components_match_the_srgb_surface() {
        // Two fresh Hydrogen profiles, also covered by CSS Color WPT
        // parsing/color-computed-color-mix-function.html.
        for (args, expected) in [
            ("red,blue", [128,0,128,255]),
            ("red 20%,blue", [51,0,204,255]),
            ("red 25%,blue 70%", [67,0,188,242]),
            ("red 10%, blue 10%", [128,0,128,51]),
            ("red 100%,blue 100%", [128,0,128,255]),
            ("rgba(255,0,0,.5), blue", [85,0,170,192]),
            ("transparent,blue 30%", [0,0,255,77]),
            ("transparent,transparent", [0; 4]),
            ("currentcolor,red", [128,64,0,255]),
            ("currentcolor 0%, red", [255,0,0,255]),
            ("currentcolor 50%, currentcolor 25%", [0,128,0,191]),
            ("color-mix(in srgb,red,blue),white", [191,128,191,255]),
            ("currentcolor,color-mix(in srgb,green 40%,transparent)", [0,128,0,179]),
            ("color-mix(in srgb,currentcolor,red),black 25%", [96,48,0,255]),
            ("red 0%,blue 0%", [128,0,128,0]),
            ("red 50%,50% blue", [128,0,128,255]),
            ("20% red,blue", [51,0,204,255]),
            ("red calc(50%),blue", [128,0,128,255]),
            ("red calc(170%),blue", [255,0,0,255]),
            ("red calc(0% - 10%),blue", [0,0,255,255]),
            ("rgb(1 253 52),rgb(252 41 79)", [127,147,66,255]),
            ("lime 44.444%, yellow 51.6%", [137,255,0,245]),
        ] {
            check(args, expected);
        }
    }

    #[test]
    fn nested_mixes_preserve_alpha_and_extended_channels_until_the_final_conversion() {
        check("color-mix(in srgb,red 0%,blue 0%),lime", [0,255,0,128]);
        check("color-mix(in srgb,transparent 20%,blue 20%),red 20%", [142,0,113,92]);
        check("color(srgb 1.5 0 -1),color(srgb -.5 0 1)", [128,0,0,255]);
        check("color(srgb 1 0 0 / .5),blue", [85,0,170,191]);
        check("red,calc((10% + 20%) * 2) blue", [102,0,153,255]);
        check("#1230, #aabbcc80", [170,187,204,64]);
        check("rgb(255,0,0),hsl(240 100% 50%)", [128,0,128,255]);
    }

    #[test]
    fn rejects_invalid_stops_and_unsupported_interpolation_without_using_a_fallback() {
        // CSS Color WPT parsing/color-invalid-color-mix-function.html.
        for args in [
            "", "in srgb,", "in srgb,red", "in srgb,red,", "in srgb,,blue",
            "in srgb,red,blue,white", "in srgb,red 101%,blue", "in srgb,red -1%,blue",
            "in srgb,10% red 20%,blue", "in srgb,red 10% 20%,blue", "in srgb,bad,green",
            "in srgb,red 0,blue", "in srgb,red calc(50),blue", "in srgb,red calc(0px + 40%),blue",
            "in srgb,red calc(40% + 1px - 1px),blue", "in srgb,red,blue blue",
            "srgb,blue,red", "in srgb,red,rgb(1 2 3", "in srgb,red),blue(",
            "in srgb,red,blue) extra(", "in srgb,red 1e999%,green", "in srgb,0% bad,red",
            "in srgb,red,color-mix(in xyz,blue,black)", "in srgb,rgb(none 1 2),blue",
            "in oklab,red,blue", "in srgb-linear,red,blue", "in lch longer hue,red,blue",
        ] {
            let sheet = format!("div {{ color: red; color: color-mix({args}) }}");
            assert!(matches!(crate::Styles::default().add(sheet.as_bytes()), Err(Unsupported(_))), "{args}");
        }
    }

    #[test]
    fn limits_apply_to_bytes_depth_and_total_work_across_both_branches() {
        let mut deep = String::from("red");
        for _ in 0..MAX_DEPTH { deep = format!("color-mix(in srgb,{deep},white)"); }
        assert!(Mix::parse(&deep).is_ok());
        let extra = format!("color-mix(in srgb,white,{deep})");
        assert_eq!(Mix::parse(&extra).unwrap_err(), Limit);
        let mut broad = String::from("blue");
        for _ in 0..6 { broad = format!("color-mix(in srgb,{broad},{broad})"); }
        assert!(Mix::parse(&format!("color-mix(in srgb,red,{broad})")).is_ok());
        let extra = format!("color-mix(in srgb,{broad},color-mix(in srgb,blue,red))");
        assert_eq!(Mix::parse(&extra).unwrap_err(), Limit);
        let padded = format!("color-mix(in srgb,red,{}blue)", " ".repeat(MAX_BYTES));
        assert_eq!(Mix::parse(&padded).unwrap_err(), Limit);
    }
}
