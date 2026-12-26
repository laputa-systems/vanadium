use web_dom::Error::Unsupported;
use web_dom::Result;

use crate::Color;

pub(super) fn parse(text: &str) -> Result<Color> {
    let error = Unsupported("CSS color");
    if let Some(hex) = text.strip_prefix('#') {
        if !matches!(hex.len(), 3 | 4 | 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(error);
        }
        let width = if hex.len() <= 4 { 1 } else { 2 };
        let mut channels = [255; 4];
        for (i, channel) in channels.iter_mut().enumerate().take(hex.len() / width) {
            let value = u8::from_str_radix(&hex[i * width..(i + 1) * width], 16).map_err(|_| error)?;
            *channel = if width == 1 { value * 17 } else { value };
        }
        return Ok(Color(channels));
    }
    if let Some((name, args)) = text.split_once('(') {
        return function(name, args.strip_suffix(')').ok_or(error)?).ok_or(error);
    }
    let packed: u32 = match text {
        "transparent" => return Ok(Color::default()),
        "aliceblue" => 0xf0f8ff,
        "antiquewhite" => 0xfaebd7,
        "aqua" | "cyan" => 0x00ffff,
        "aquamarine" => 0x7fffd4,
        "azure" => 0xf0ffff,
        "beige" => 0xf5f5dc,
        "bisque" => 0xffe4c4,
        "black" => 0x000000,
        "blanchedalmond" => 0xffebcd,
        "blue" => 0x0000ff,
        "blueviolet" => 0x8a2be2,
        "brown" => 0xa52a2a,
        "burlywood" => 0xdeb887,
        "cadetblue" => 0x5f9ea0,
        "chartreuse" => 0x7fff00,
        "chocolate" => 0xd2691e,
        "coral" => 0xff7f50,
        "cornflowerblue" => 0x6495ed,
        "cornsilk" => 0xfff8dc,
        "crimson" => 0xdc143c,
        "darkblue" => 0x00008b,
        "darkcyan" => 0x008b8b,
        "darkgoldenrod" => 0xb8860b,
        "darkgray" | "darkgrey" => 0xa9a9a9,
        "darkgreen" => 0x006400,
        "darkkhaki" => 0xbdb76b,
        "darkmagenta" => 0x8b008b,
        "darkolivegreen" => 0x556b2f,
        "darkorange" => 0xff8c00,
        "darkorchid" => 0x9932cc,
        "darkred" => 0x8b0000,
        "darksalmon" => 0xe9967a,
        "darkseagreen" => 0x8fbc8f,
        "darkslateblue" => 0x483d8b,
        "darkslategray" | "darkslategrey" => 0x2f4f4f,
        "darkturquoise" => 0x00ced1,
        "darkviolet" => 0x9400d3,
        "deeppink" => 0xff1493,
        "deepskyblue" => 0x00bfff,
        "dimgray" | "dimgrey" => 0x696969,
        "dodgerblue" => 0x1e90ff,
        "firebrick" => 0xb22222,
        "floralwhite" => 0xfffaf0,
        "forestgreen" => 0x228b22,
        "fuchsia" | "magenta" => 0xff00ff,
        "gainsboro" => 0xdcdcdc,
        "ghostwhite" => 0xf8f8ff,
        "gold" => 0xffd700,
        "goldenrod" => 0xdaa520,
        "gray" | "grey" => 0x808080,
        "green" => 0x008000,
        "greenyellow" => 0xadff2f,
        "honeydew" => 0xf0fff0,
        "hotpink" => 0xff69b4,
        "indianred" => 0xcd5c5c,
        "indigo" => 0x4b0082,
        "ivory" => 0xfffff0,
        "khaki" => 0xf0e68c,
        "lavender" => 0xe6e6fa,
        "lavenderblush" => 0xfff0f5,
        "lawngreen" => 0x7cfc00,
        "lemonchiffon" => 0xfffacd,
        "lightblue" => 0xadd8e6,
        "lightcoral" => 0xf08080,
        "lightcyan" => 0xe0ffff,
        "lightgoldenrodyellow" => 0xfafad2,
        "lightgray" | "lightgrey" => 0xd3d3d3,
        "lightgreen" => 0x90ee90,
        "lightpink" => 0xffb6c1,
        "lightsalmon" => 0xffa07a,
        "lightseagreen" => 0x20b2aa,
        "lightskyblue" => 0x87cefa,
        "lightslategray" | "lightslategrey" => 0x778899,
        "lightsteelblue" => 0xb0c4de,
        "lightyellow" => 0xffffe0,
        "lime" => 0x00ff00,
        "limegreen" => 0x32cd32,
        "linen" => 0xfaf0e6,
        "maroon" => 0x800000,
        "mediumaquamarine" => 0x66cdaa,
        "mediumblue" => 0x0000cd,
        "mediumorchid" => 0xba55d3,
        "mediumpurple" => 0x9370db,
        "mediumseagreen" => 0x3cb371,
        "mediumslateblue" => 0x7b68ee,
        "mediumspringgreen" => 0x00fa9a,
        "mediumturquoise" => 0x48d1cc,
        "mediumvioletred" => 0xc71585,
        "midnightblue" => 0x191970,
        "mintcream" => 0xf5fffa,
        "mistyrose" => 0xffe4e1,
        "moccasin" => 0xffe4b5,
        "navajowhite" => 0xffdead,
        "navy" => 0x000080,
        "oldlace" => 0xfdf5e6,
        "olive" => 0x808000,
        "olivedrab" => 0x6b8e23,
        "orange" => 0xffa500,
        "orangered" => 0xff4500,
        "orchid" => 0xda70d6,
        "palegoldenrod" => 0xeee8aa,
        "palegreen" => 0x98fb98,
        "paleturquoise" => 0xafeeee,
        "palevioletred" => 0xdb7093,
        "papayawhip" => 0xffefd5,
        "peachpuff" => 0xffdab9,
        "peru" => 0xcd853f,
        "pink" => 0xffc0cb,
        "plum" => 0xdda0dd,
        "powderblue" => 0xb0e0e6,
        "purple" => 0x800080,
        "rebeccapurple" => 0x663399,
        "red" => 0xff0000,
        "rosybrown" => 0xbc8f8f,
        "royalblue" => 0x4169e1,
        "saddlebrown" => 0x8b4513,
        "salmon" => 0xfa8072,
        "sandybrown" => 0xf4a460,
        "seagreen" => 0x2e8b57,
        "seashell" => 0xfff5ee,
        "sienna" => 0xa0522d,
        "silver" => 0xc0c0c0,
        "skyblue" => 0x87ceeb,
        "slateblue" => 0x6a5acd,
        "slategray" | "slategrey" => 0x708090,
        "snow" => 0xfffafa,
        "springgreen" => 0x00ff7f,
        "steelblue" => 0x4682b4,
        "tan" => 0xd2b48c,
        "teal" => 0x008080,
        "thistle" => 0xd8bfd8,
        "tomato" => 0xff6347,
        "turquoise" => 0x40e0d0,
        "violet" => 0xee82ee,
        "wheat" => 0xf5deb3,
        "white" => 0xffffff,
        "whitesmoke" => 0xf5f5f5,
        "yellow" => 0xffff00,
        "yellowgreen" => 0x9acd32,
        _ => return Err(error),
    };
    let [_, r, g, b] = packed.to_be_bytes();
    Ok(Color([r, g, b, 255]))
}

fn number(text: &str) -> Option<f64> {
    if text.ends_with('.') || text.contains(".e") {
        return None;
    }
    let value = text.parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

fn component(text: &str, scale: f64) -> Option<f64> {
    match text.strip_suffix('%') {
        Some(percent) => Some(number(percent)? / 100.0),
        None => Some(number(text)? / scale),
    }
}

fn hue(text: &str) -> Option<f64> {
    for (unit, period) in [("deg", 360.0), ("turn", 1.0), ("grad", 400.0), ("rad", std::f64::consts::TAU)] {
        if let Some(angle) = text.strip_suffix(unit) {
            return Some(number(angle)?.rem_euclid(period) / period * 360.0);
        }
    }
    Some(number(text)?.rem_euclid(360.0))
}

fn hsl(hue: f64, saturation: f64, lightness: f64) -> [f64; 3] {
    let light = lightness.clamp(0.0, 1.0);
    let amplitude = saturation.max(0.0) * light.min(1.0 - light);
    [0.0, 8.0, 4.0].map(|offset| {
        let k = (offset + hue / 30.0) % 12.0;
        light - amplitude * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

fn hwb(hue: f64, white: f64, black: f64) -> [f64; 3] {
    if white + black >= 1.0 {
        [white / (white + black); 3]
    } else {
        hsl(hue, 1.0, 0.5).map(|c| c * (1.0 - white - black) + white)
    }
}

fn encode_srgb(linear: f64) -> f64 {
    if linear <= 0.0031308 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    }
}

fn byte(value: f64) -> u8 {
    (value.clamp(0.0, 1.0) as f32 * 255.0).round() as u8
}

enum Space {
    Rgb,
    Hsl,
    Hwb,
    Srgb,
    LinearSrgb,
}

fn function(name: &str, args: &str) -> Option<Color> {
    let legacy = args.contains(',');
    let (space, args) = match name {
        "rgb" | "rgba" => (Space::Rgb, args),
        "hsl" | "hsla" => (Space::Hsl, args),
        "hwb" if !legacy => (Space::Hwb, args),
        "color" if !legacy => {
            let (space, rest) = args.trim_ascii_start().split_once(|c: char| c.is_ascii_whitespace())?;
            match space {
                "srgb" => (Space::Srgb, rest),
                "srgb-linear" => (Space::LinearSrgb, rest),
                _ => return None,
            }
        }
        _ => return None,
    };
    let (channels, alpha) = if legacy {
        let mut parts = args.split(',').map(str::trim_ascii);
        let channels = [parts.next()?, parts.next()?, parts.next()?];
        let alpha = parts.next().unwrap_or("1");
        if parts.next().is_some() {
            return None;
        }
        (channels, alpha)
    } else {
        let (args, alpha) = args.split_once('/').unwrap_or((args, "1"));
        let mut parts = args.split_ascii_whitespace();
        let missing = |s| if s == "none" { "0" } else { s };
        let channels = [parts.next()?, parts.next()?, parts.next()?].map(missing);
        if parts.next().is_some() {
            return None;
        }
        (channels, missing(alpha.trim_ascii()))
    };
    let [x, y, z] = channels;
    let rgb = match space {
        Space::Rgb => {
            if legacy && channels.iter().any(|c| c.ends_with('%') != x.ends_with('%')) {
                return None;
            }
            [component(x, 255.0)?, component(y, 255.0)?, component(z, 255.0)?]
        }
        Space::Hsl => {
            if legacy && !(y.ends_with('%') && z.ends_with('%')) {
                return None;
            }
            hsl(hue(x)?, component(y, 100.0)?, component(z, 100.0)?)
        }
        Space::Hwb => hwb(hue(x)?, component(y, 100.0)?, component(z, 100.0)?),
        Space::Srgb | Space::LinearSrgb => {
            let rgb = [component(x, 1.0)?, component(y, 1.0)?, component(z, 1.0)?];
            if matches!(space, Space::LinearSrgb) { rgb.map(encode_srgb) } else { rgb }
        }
    };
    let [r, g, b] = rgb.map(byte);
    Some(Color([r, g, b, byte(component(alpha, 1.0)?)]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Buf, Cascade, Element, Source, Styles, declarations};

    fn check(input: &str, expected: [u8; 4]) {
        assert_eq!(parse(input), Ok(Color(expected)), "{input}");
    }

    #[test]
    fn keywords_aliases_and_hex() {
        check("aliceblue", [240, 248, 255, 255]);
        check("mediumvioletred", [199, 21, 133, 255]);
        check("rebeccapurple", [102, 51, 153, 255]);
        check("yellowgreen", [154, 205, 50, 255]);
        check("transparent", [0; 4]);
        for name in ["lightslategray", "lightslategrey"] {
            check(name, [119, 136, 153, 255]);
        }
        check("#09f", [0, 153, 255, 255]);
        check("#09f4", [0, 153, 255, 68]);
        check("#ab53d2", [171, 83, 210, 255]);
        check("#ab53d27f", [171, 83, 210, 127]);
    }

    #[test]
    fn srgb_units_aliases_clamping_and_missing_components() {
        check("rgb(50%, 10%, 30%, 50%)", [128, 26, 77, 128]);
        check("rgba(-1.2, 2.5, 1e3)", [0, 3, 255, 255]);
        check("rgba(300,0,30,-.1)", [255, 0, 30, 0]);
        check("rgb(+1e2 50% 0 / 2)", [100, 128, 0, 255]);
        check("rgba(100% 0 10/25%)", [255, 0, 10, 64]);
        check("rgb(none 15 none / none)", [0, 15, 0, 0]);
        check("color( srgb .25 50% 1 / .4)", [64, 128, 255, 102]);
        check("color(srgb-linear 0 .5 100%)", [0, 188, 255, 255]);
    }

    #[test]
    fn hsl_hue_units_wrap_and_lightness() {
        for hue in ["180", "-180deg", "900deg", "200grad", "3.141592653589793rad", "1.5turn"] {
            check(&format!("hsl({hue} 100% 50%)"), [0, 255, 255, 255]);
        }
        check("hsla(120, 30%, 50%)", [89, 166, 89, 255]);
        check("hsl(120, 30%, 50%, 25%)", [89, 166, 89, 64]);
        check("hsla(none 100 50% / 120%)", [255, 0, 0, 255]);
        check("hsl(30 -50% 60)", [153, 153, 153, 255]);
        check("hsl(300 50% 150%)", [255; 4]);
        check("hsl(300 50 -5 / 0)", [0; 4]);
    }

    #[test]
    fn hwb_preserves_ratios_when_white_and_black_exceed_the_gamut() {
        check("hwb(0 200% 100%)", [170, 170, 170, 255]);
        check("hwb(45 40 80 / 20%)", [85, 85, 85, 51]);
        check("hwb(-.5turn 10% none / .5)", [26, 255, 255, 128]);
        check("hwb(150 20% 10%)", [51, 230, 140, 255]);
    }

    #[test]
    fn hwb_rounds_half_channels_up_before_compositing() {
        check("hwb(320deg 30% 40%)", [153, 77, 128, 255]);
        check("hwb(220 30% 10%)", [77, 128, 230, 255]);
        check("hwb(220 30% 10% / 35%)", [77, 128, 230, 89]);
        assert_eq!(parse("hwb(220 30% 10% / 35%)"), parse("rgb(30% 50% 90% / 35%)"));
    }

    #[test]
    fn hwb_keeps_negative_components_until_srgb_conversion() {
        check("hwb(220 -40% 15%)", [0, 4, 217, 255]);
        check("hwb(220 0% 15%)", [0, 72, 217, 255]);
        check("hwb(40 15% -40%)", [255, 251, 38, 255]);
    }

    #[test]
    fn rejects_invalid_literals_and_unsupported_expressions() {
        for input in [
            "current-color", "dark gray", "bluish", "#12345", "#ggg", "rgb()", "rgb(0 0)",
            "rgb(1 2 3 4)", "rgb(1 2 3 /)", "rgb(1 2 3/0/0)", "rgb(1,2,3,)", "rgb(1,,3)",
            "rgb(1%, 2, 3)", "rgb(1, 2 3)", "rgb(1 2 3, 1)", "rgb(1,2,3 / 40%)",
            "rgba(1,2,none)", "rgba(1,2,3,none)", "rgb(1. 2 3)", "rgb(1.e2 2 3)",
            "rgb(1 2 nan)", "rgb(inf 0 0)", "rgb(0% 0 0 / none%)", "rgb(0 0 0) trailing",
            "hsl(0,100,50%)", "hsla(none,0%,0%,0)", "hsl(90% 20% 30%)", "hsl(60px 1 2)",
            "hwb(1,2%,3%)", "hwb(1rad 2% 3% / 1deg)", "hwba(0 0 0 / .3)",
            "color(srgb 1 0)", "color(srgb, 0, 0, 0)", "srgb(0 0 0)", "color(display-p3 1 0 0)",
            "rgb(from red r g b)", "rgb(calc(1 + 2) 0 0)", "var(--red)",
        ] {
            let sheet = format!("div {{ background: red; background-color: {input} }}");
            assert_eq!(Styles::default().add(sheet.as_bytes()), Err(Unsupported("CSS color")), "{input}");
        }
    }

    #[test]
    fn comments_at_function_boundaries_preserve_tokens() -> Result<()> {
        let mut styles = Styles::default();
        styles.add(b"div {background: rgb(/* red */0\t, 51, 255/* blue */)}")?;
        let element = Element { tag: "div".into(), attributes: Buf::new() };
        let mut cascade = Cascade::user_agent(&element, crate::TEST_VIEWPORT);
        cascade.apply(styles.rules.as_slice()[0].declarations.as_slice(), Source::Sheet([0, 0, 1]));
        assert_eq!(cascade.compute(None).background, Color([0, 51, 255, 255]));
        assert!(styles.add(b"div {background: rgb(1/**/2,0,0)}").is_err());
        Ok(())
    }

    #[test]
    fn stylesheet_and_inline_colors_share_the_cascade() -> Result<()> {
        let mut styles = Styles::default();
        styles.add(b"div {background: PaleTurquoise; background-color: HSL(240DEG 100% 50%) !important}")?;
        let element = Element { tag: "div".into(), attributes: Buf::new() };
        let mut cascade = Cascade::user_agent(&element, crate::TEST_VIEWPORT);
        cascade.apply(styles.rules.as_slice()[0].declarations.as_slice(), Source::Sheet([0, 0, 1]));
        let inline = declarations("background: RGBA(255, 0, 0, 50%)")?;
        cascade.apply(inline.as_slice(), Source::Inline);
        assert_eq!(cascade.compute(None).background, Color([0, 0, 255, 255]));
        let inline = declarations("background: HWB(0 0% 0% / .5) !important")?;
        cascade.apply(inline.as_slice(), Source::Inline);
        assert_eq!(cascade.compute(None).background, Color([255, 0, 0, 128]));
        Ok(())
    }
}
