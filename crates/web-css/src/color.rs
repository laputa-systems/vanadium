mod mix;

pub(super) use mix::Mix;
use web_dom::Error::{Limit, Unsupported};
use web_dom::Result;

use crate::Color;

/// Straight extended sRGB with unrounded components for inheritance and interpolation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ComputedColor([f64; 4]);

impl From<Color> for ComputedColor {
    fn from(color: Color) -> Self {
        Self(color.0.map(|v| f64::from(v) / 255.))
    }
}

impl ComputedColor {
    /// Clip and quantize once the final paint color is known.
    pub fn to_color(self) -> Color {
        Color(self.0.map(byte))
    }
}

pub(super) fn parse(text: &str) -> Result<ComputedColor> {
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
        return Ok(Color(channels).into());
    }
    if let Some((name, args)) = text.split_once('(') {
        let mut channels = function(name, args.strip_suffix(')').ok_or(error)?).ok_or(error)?;
        if !channels.iter().all(|v| v.is_finite()) { return Err(Limit); }
        if matches!(name, "rgb" | "rgba" | "hsl" | "hsla" | "hwb") {
            // Legacy sRGB colors have bounded channels and byte alpha in Hydrogen.
            channels = channels.map(|v| v.clamp(0., 1.));
            channels[3] = f64::from(byte(channels[3])) / 255.;
        }
        return Ok(ComputedColor(channels));
    }
    let packed: u32 = match text {
        "transparent" => return Ok(ComputedColor::default()),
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
        _ => return system_color(text).map(ComputedColor::from).ok_or(error),
    };
    let [_, r, g, b] = packed.to_be_bytes();
    Ok(Color([r, g, b, 255]).into())
}

// Fixed light desktop palette measured in Hydrogen. Keep roles separate even
// when their colors coincide. Only CSS Color 4 Appendix A aliases share arms.
// https://www.w3.org/TR/css-color-4/#deprecated-system-colors
fn system_color(text: &str) -> Option<Color> {
    Some(Color(match text {
        "accentcolor" => [0, 117, 255, 255],
        "accentcolortext" => [255; 4],
        "activetext" => [255, 0, 0, 255],
        "buttonborder" | "activeborder" | "inactiveborder" | "threeddarkshadow"
        | "threedhighlight" | "threedlightshadow" | "threedshadow" | "windowframe" => [0, 0, 0, 255],
        "buttonface" | "buttonhighlight" | "buttonshadow" | "threedface" => [239, 239, 239, 255],
        "buttontext" => [0, 0, 0, 255],
        "canvas" | "activecaption" | "appworkspace" | "background" | "inactivecaption"
        | "infobackground" | "menu" | "scrollbar" | "window" => [255; 4],
        "canvastext" | "captiontext" | "infotext" | "menutext" | "windowtext" => [0, 0, 0, 255],
        "field" => [255; 4],
        "fieldtext" => [0, 0, 0, 255],
        "graytext" | "inactivecaptiontext" => [128, 128, 128, 255],
        "highlight" => [0, 65, 198, 204],
        "highlighttext" => [255; 4],
        "linktext" => [0, 0, 238, 255],
        "mark" => [255, 255, 0, 255],
        "marktext" => [0, 0, 0, 255],
        "selecteditem" => [25, 103, 210, 255],
        "selecteditemtext" => [255; 4],
        "visitedtext" => [85, 26, 139, 255],
        _ => return None,
    }))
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
    if linear.abs() <= 0.0031308 {
        12.92 * linear
    } else {
        (1.055 * linear.abs().powf(1.0 / 2.4) - 0.055).copysign(linear)
    }
}

fn byte(value: f64) -> u8 {
    (value.clamp(0.0, 1.0) as f32 * 255.0).round() as u8
}

enum Space {
    Rgb,
    Hsl,
    Hwb,
    Color(Predefined),
    Lab(Lab, Coordinates),
}

enum Lab {
    Cie,
    Ok,
}

enum Coordinates {
    Cartesian,
    Polar,
}

enum Predefined {
    Srgb,
    LinearSrgb,
    DisplayP3,
    LinearDisplayP3,
    A98Rgb,
    ProPhotoRgb,
    Rec2020,
    XyzD50,
    XyzD65,
}

// CSS Color 4, https://www.w3.org/TR/css-color-4/#color-conversion-code
// Rows transform linear channels to XYZ at the source white point.
type Matrix = [[f64; 3]; 3];

const P3_TO_XYZ: Matrix = [
    [608311.0 / 1250200.0, 189793.0 / 714400.0, 198249.0 / 1000160.0],
    [35783.0 / 156275.0, 247089.0 / 357200.0, 198249.0 / 2500400.0],
    [0.0, 32229.0 / 714400.0, 5220557.0 / 5000800.0],
];
const A98_TO_XYZ: Matrix = [
    [573536.0 / 994567.0, 263643.0 / 1420810.0, 187206.0 / 994567.0],
    [591459.0 / 1989134.0, 6239551.0 / 9945670.0, 374412.0 / 4972835.0],
    [53769.0 / 1989134.0, 351524.0 / 4972835.0, 4929758.0 / 4972835.0],
];
const PROPHOTO_TO_XYZ: Matrix = [
    [0.7977666449006423, 0.13518129740053308, 0.0313477341283922],
    [0.2880748288194013, 0.711835234241873, 0.00008993693872564],
    [0.0, 0.0, 0.8251046025104602],
];
const REC2020_TO_XYZ: Matrix = [
    [63426534.0 / 99577255.0, 20160776.0 / 139408157.0, 47086771.0 / 278816314.0],
    [26158966.0 / 99577255.0, 472592308.0 / 697040785.0, 8267143.0 / 139408157.0],
    [0.0, 19567812.0 / 697040785.0, 295819943.0 / 278816314.0],
];
// Bradford adaptation for ProPhoto RGB and xyz-d50.
const D50_TO_D65: Matrix = [
    [0.955473421488075, -0.02309845494876471, 0.06325924320057072],
    [-0.0283697093338637, 1.0099953980813041, 0.021041441191917323],
    [0.012314014864481998, -0.020507649298898964, 1.330365926242124],
];
const XYZ_TO_SRGB: Matrix = [
    [12831.0 / 3959.0, -329.0 / 214.0, -1974.0 / 3959.0],
    [-851781.0 / 878810.0, 1648619.0 / 878810.0, 36519.0 / 878810.0],
    [705.0 / 12673.0, -2585.0 / 12673.0, 705.0 / 667.0],
];

fn transform(matrix: &Matrix, [x, y, z]: [f64; 3]) -> [f64; 3] {
    matrix.map(|[a, b, c]| a * x + b * y + c * z)
}

fn lab_to_xyz_d50(lightness: f64, a: f64, b: f64) -> [f64; 3] {
    const WHITE: [f64; 3] = [0.3457 / 0.3585, 1.0, (1.0 - 0.3457 - 0.3585) / 0.3585];
    // Keep the offset out of the linear branch for near-black precision.
    let y = lightness / 116.0;
    let inverse = |t: f64| {
        let f = t + 16.0 / 116.0;
        if f > 6.0 / 29.0 { f.powi(3) } else { t * (116.0 * 27.0 / 24389.0) }
    };
    [inverse(y + a / 500.0) * WHITE[0], inverse(y), inverse(y - b / 200.0) * WHITE[2]]
}

fn oklab_to_xyz_d65(lightness: f64, a: f64, b: f64) -> [f64; 3] {
    const OKLAB_TO_LMS_ROOT: Matrix = [
        [1.0, 0.3963377773761749, 0.2158037573099136],
        [1.0, -0.1055613458156586, -0.0638541728258133],
        [1.0, -0.0894841775298119, -1.2914855480194092],
    ];
    const LMS_TO_XYZ: Matrix = [
        [1.2268798758459243, -0.5578149944602171, 0.2813910456659647],
        [-0.0405757452148008, 1.112286803280317, -0.0717110580655164],
        [-0.0763729366746601, -0.4214933324022432, 1.5869240198367816],
    ];
    let roots = transform(&OKLAB_TO_LMS_ROOT, [lightness, a, b]);
    transform(&LMS_TO_XYZ, roots.map(|c| c.powi(3)))
}

impl Lab {
    fn into_srgb(self, coordinates: Coordinates, [l, x, y]: [&str; 3]) -> Option<[f64; 3]> {
        // CSS Color 4 section 9. Percentages use different reference
        // ranges for lightness, the opponent axes and polar chroma.
        let (lightness, axis, chroma) = match self {
            Self::Cie => (100.0, 125.0, 150.0),
            Self::Ok => (1.0, 0.4, 0.4),
        };
        let l = component(l, lightness)?.clamp(0.0, 1.0);
        let (a, b) = match coordinates {
            Coordinates::Cartesian => (component(x, axis)? * axis, component(y, axis)? * axis),
            Coordinates::Polar => {
                let c = (component(x, chroma)? * chroma).max(0.0);
                let (sin, cos) = hue(y)?.to_radians().sin_cos();
                (c * cos, c * sin)
            }
        };
        if !a.is_finite() || !b.is_finite() { return None; }
        // Preserve endpoint lightness before clipping out-of-gamut channels.
        // Blue moves L the least of the three sRGB primaries. At the byte
        // rounding boundaries (0,0,0.5) and (255,255,254.5), normalized CIE
        // L is 0.0000831 and 0.9998956, OKLab L is 0.02411 and 0.9998612.
        // Inside this conservative margin every in-gamut color rounds alike.
        const ENDPOINT_MARGIN: f64 = 0.00008;
        if l <= ENDPOINT_MARGIN { return Some([0.0; 3]); }
        if l >= 1.0 - ENDPOINT_MARGIN { return Some([1.0; 3]); }
        match self {
            Self::Cie => Predefined::XyzD50.into_srgb(lab_to_xyz_d50(l * lightness, a, b)),
            Self::Ok => Predefined::XyzD65.into_srgb(oklab_to_xyz_d65(l, a, b)),
        }
    }
}

fn decode_p3(c: f64) -> f64 {
    if c.abs() <= 0.04045 {
        c / 12.92
    } else {
        ((c.abs() + 0.055) / 1.055).powf(2.4).copysign(c)
    }
}

fn decode_prophoto(c: f64) -> f64 {
    if c.abs() <= 16.0 / 512.0 { c / 16.0 } else { c.abs().powf(1.8).copysign(c) }
}

impl Predefined {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "srgb" => Self::Srgb,
            "srgb-linear" => Self::LinearSrgb,
            "display-p3" => Self::DisplayP3,
            "display-p3-linear" => Self::LinearDisplayP3,
            "a98-rgb" => Self::A98Rgb,
            "prophoto-rgb" => Self::ProPhotoRgb,
            "rec2020" => Self::Rec2020,
            "xyz-d50" => Self::XyzD50,
            "xyz" | "xyz-d65" => Self::XyzD65,
            _ => return None,
        })
    }

    fn into_srgb(self, channels: [f64; 3]) -> Option<[f64; 3]> {
        // Extended channels affect all three outputs. Clip only at the final
        // byte conversion. The current sRGB surface does no gamut mapping.
        let xyz_d65 = match self {
            Self::Srgb => return Some(channels),
            Self::LinearSrgb => return Some(channels.map(encode_srgb)),
            Self::DisplayP3 => transform(&P3_TO_XYZ, channels.map(decode_p3)),
            Self::LinearDisplayP3 => transform(&P3_TO_XYZ, channels),
            Self::A98Rgb => {
                let linear = channels.map(|c| c.abs().powf(563.0 / 256.0).copysign(c));
                transform(&A98_TO_XYZ, linear)
            }
            Self::ProPhotoRgb => {
                let xyz_d50 = transform(&PROPHOTO_TO_XYZ, channels.map(decode_prophoto));
                transform(&D50_TO_D65, xyz_d50)
            }
            Self::Rec2020 => {
                let linear = channels.map(|c| c.abs().powf(2.4).copysign(c));
                transform(&REC2020_TO_XYZ, linear)
            }
            Self::XyzD50 => transform(&D50_TO_D65, channels),
            Self::XyzD65 => channels,
        };
        let linear = transform(&XYZ_TO_SRGB, xyz_d65);
        linear.into_iter().all(f64::is_finite).then(|| linear.map(encode_srgb))
    }
}

fn function(name: &str, args: &str) -> Option<[f64; 4]> {
    let legacy = args.contains(',');
    let (space, args) = match name {
        "rgb" | "rgba" => (Space::Rgb, args),
        "hsl" | "hsla" => (Space::Hsl, args),
        "hwb" if !legacy => (Space::Hwb, args),
        "lab" if !legacy => (Space::Lab(Lab::Cie, Coordinates::Cartesian), args),
        "lch" if !legacy => (Space::Lab(Lab::Cie, Coordinates::Polar), args),
        "oklab" if !legacy => (Space::Lab(Lab::Ok, Coordinates::Cartesian), args),
        "oklch" if !legacy => (Space::Lab(Lab::Ok, Coordinates::Polar), args),
        "color" if !legacy => {
            let (space, rest) = args.trim_ascii_start().split_once(|c: char| c.is_ascii_whitespace())?;
            (Space::Color(Predefined::parse(space)?), rest)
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
        Space::Lab(lab, coordinates) => lab.into_srgb(coordinates, channels)?,
        Space::Color(space) => space.into_srgb([
            component(x, 1.0)?, component(y, 1.0)?, component(z, 1.0)?,
        ])?,
    };
    let [r, g, b] = rgb;
    Some([r, g, b, component(alpha, 1.0)?.clamp(0., 1.)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Buf, Cascade, Element, Source, Styles, declarations};

    fn check(input: &str, expected: [u8; 4]) {
        assert_eq!(parse(input).map(ComputedColor::to_color), Ok(Color(expected)), "{input}");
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
    fn light_desktop_system_colors_and_deprecated_equivalents() -> Result<()> {
        let element = Element { tag: "div".into(), attributes: Buf::new() };
        for (names, expected) in [
            ("AccentColor", [0, 117, 255, 255]),
            ("ActiveText", [255, 0, 0, 255]),
            ("ButtonFace ButtonHighlight ButtonShadow ThreeDFace", [239, 239, 239, 255]),
            ("GrayText InactiveCaptionText", [128, 128, 128, 255]),
            ("Highlight", [0, 65, 198, 204]),
            ("LinkText", [0, 0, 238, 255]),
            ("Mark", [255, 255, 0, 255]),
            ("SelectedItem", [25, 103, 210, 255]),
            ("VisitedText", [85, 26, 139, 255]),
            ("AccentColorText Field HighlightText SelectedItemText", [255; 4]),
            ("Canvas ActiveCaption AppWorkspace Background InactiveCaption InfoBackground Menu Scrollbar Window", [255; 4]),
            ("ButtonText FieldText MarkText", [0, 0, 0, 255]),
            ("CanvasText CaptionText InfoText MenuText WindowText", [0, 0, 0, 255]),
            ("ButtonBorder ActiveBorder InactiveBorder ThreeDDarkShadow ThreeDHighlight ThreeDLightShadow ThreeDShadow WindowFrame", [0, 0, 0, 255]),
        ] {
            for name in names.split_ascii_whitespace() {
                let mut cascade = Cascade::user_agent(&element, crate::TEST_VIEWPORT);
                let inline = declarations(&format!("color: {name}; background-color: currentColor"))?;
                cascade.apply(inline.as_slice(), Source::Inline);
                let style = cascade.compute(None);
                assert_eq!(style.color, Color(expected), "{name}");
                assert_eq!(style.background, style.color, "{name}");
            }
        }
        Ok(())
    }

    #[test]
    fn system_colors_in_shorthands_keep_straight_alpha() -> Result<()> {
        let mut styles = Styles::default();
        styles.add(b"div { background: HiGhLiGhT; border: 2px solid SELECTEDITEM }")?;
        let element = Element { tag: "div".into(), attributes: Buf::new() };
        let mut cascade = Cascade::user_agent(&element, crate::TEST_VIEWPORT);
        cascade.apply(styles.rules.as_slice()[0].declarations.as_slice(), Source::Sheet([0, 0, 1]));
        let style = cascade.compute(None);
        assert_eq!(style.background, Color([0, 65, 198, 204]));
        assert!(style.border.iter().all(|edge| edge.color == Color([25, 103, 210, 255])));
        assert!(declarations("color-scheme: dark").is_err());
        Ok(())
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
    fn predefined_spaces_match_the_wpt_green_square() {
        // css/css-color/*-001.html and greensquare-ref.html
        for input in [
            "color(srgb-linear 0 0.21586 0)",
            "color(display-p3 0.21604 0.49418 0.13151)",
            "color(display-p3-linear 0.0383 0.2087 0.0156)",
            "color(a98-rgb 0.281363 0.498012 0.116746)",
            "color(prophoto-rgb 0.230479 0.395789 0.129968)",
            "color(rec2020 0.3323222 0.5097924 0.1917788)",
            "color(xyz 0.07719 0.15438 0.02573)",
            "color(xyz-d65 0.07719 0.15438 0.02573)",
            "color(xyz-d50 0.08312 0.154746 0.020961)",
        ] {
            check(input, [0, 128, 0, 255]);
        }
    }

    #[test]
    fn transfer_curves_and_adaptation_preserve_neutrals() {
        for (space, gray) in [
            ("srgb", 128), ("srgb-linear", 188), ("display-p3", 128),
            ("display-p3-linear", 188), ("a98-rgb", 129), ("prophoto-rgb", 146),
            ("rec2020", 120),
        ] {
            check(&format!("color({space} none 0 0 / none)"), [0; 4]);
            check(&format!("color({space} 50% .5 5e-1 / 25%)"), [gray, gray, gray, 64]);
            check(&format!("color({space} 1 1 1)"), [255; 4]);
        }
        check("color(xyz-d50 96.42957% 1 .825105)", [255; 4]);
        check("color(xyz-d65 .950456 1 1.089058)", [255; 4]);
        check("color(rec2020 .1264752 .1264752 .1264752)", [20, 20, 20, 255]);
        check("color(prophoto-rgb .02 .03 .04)", [1, 7, 11, 255]);
        check("color(display-p3 .02 .03 .04)", [5, 8, 10, 255]);
    }

    #[test]
    fn mixed_channels_distinguish_primaries_and_transfer_curves() {
        for (space, expected) in [
            ("srgb", [102, 128, 153]),
            ("srgb-linear", [170, 188, 203]),
            ("display-p3", [95, 128, 156]),
            ("display-p3-linear", [165, 188, 205]),
            ("a98-rgb", [89, 129, 155]),
            ("prophoto-rgb", [69, 151, 173]),
            ("rec2020", [64, 123, 151]),
        ] {
            let [r, g, b] = expected;
            check(&format!("color({space} .4 50% .6 / 40%)"), [r, g, b, 102]);
        }
    }

    #[test]
    fn extended_channels_are_clipped_only_in_the_destination() {
        check("color(display-p3 1 0 0)", [255, 0, 0, 255]);
        check("color(display-p3 -50% .25 .6 / 120%)", [0, 70, 160, 255]);
        check("color(display-p3-linear -.5 .25 .6 / .5)", [0, 145, 211, 128]);
        check("color(a98-rgb -.5 .25 .6 / -1)", [0, 62, 157, 0]);
        check("color(prophoto-rgb -.5 .25 .6)", [0, 113, 179, 255]);
        check("color(rec2020 -.5 .25 .6)", [0, 70, 155, 255]);
        check("color(xyz .180481 .072192 95.0532%)", [0, 0, 255, 255]);
    }

    #[test]
    fn lab_and_polar_coordinates_match_css_color_reference_pairs() {
        for (rectangular, polar, expected) in [
            ("lab(46.2775% -47.5621 48.5837)", "lch(46.2775 67.9892 134.3912)", [0, 128, 0, 255]),
            ("lab(50 40% 0)", "lch(50% 50 none)", [193, 78, 121, 255]),
            ("lab(70% -45 none / 40%)", "lch(70 30% -180deg / .4)", [27, 193, 169, 102]),
            ("oklab(51.975% -35.075% 26.92%)", "oklch(.51975 44.215% 142.495)", [0, 128, 0, 255]),
            ("oklab(.5 0.05 0)", "oklch(50% 12.5% 1turn)", [124, 87, 98, 255]),
            ("oklab(.55 0 -0.2 / .5)", "oklch(55% 50% -100grad / 50%)", [71, 97, 228, 128]),
        ] {
            check(rectangular, expected);
            check(polar, expected);
        }
        for angle in ["-90", "630deg", "300grad", "-.25turn", "4.71238898038469rad"] {
            check(&format!("oklch(55% .2 {angle})"), [71, 97, 228, 255]);
        }
    }

    #[test]
    fn lab_lightness_endpoints_and_powerless_hue() {
        for name in ["lab", "lch", "oklab", "oklch"] {
            check(&format!("{name}(none .1 .1 / none)"), [0; 4]);
            check(&format!("{name}(-10% 40 90 / 120%)"), [0, 0, 0, 255]);
            check(&format!("{name}(110% 40 90 / -1)"), [255, 255, 255, 0]);
        }
        check("oklab(.000001 .15 .15)", [0, 0, 0, 255]);
        check("oklch(99.9999% .2 45)", [255; 4]);
        // In-gamut blues just outside the endpoint margin still round away
        // from the endpoints: sRGB (0,0,0.55) and (255,255,254.45).
        check("lab(.00914123 .05704012 -.20925446)", [0, 0, 1, 255]);
        check("lab(99.9885144 -.07168606 .2632926)", [255, 255, 254, 255]);
        check("lab(.02 none none)", [0, 0, 0, 255]);
        check("lab(4 0 0)", [14, 14, 14, 255]);
        check("lab(8 0 0)", [24, 24, 24, 255]);
        check("oklab(.06 0 0)", [1, 1, 1, 255]);
        check("oklab(.998 0 0)", [254, 254, 254, 255]);
        check("lch(50% -1 270)", [119, 119, 119, 255]);
        check("oklch(.5 -100% 45)", [99, 99, 99, 255]);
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
        check("hwb(220 30% 10% / 35%)", [77, 128, 230, 89]);
        check("rgb(30% 50% 90% / 35%)", [77, 128, 230, 89]);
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
            "Canvas-Text", "GreyText", "ButtonFace()", "SelectedItem Text", "Highlight / .5",
            "AccentColorExtra", "Window\u{422}ext", "ThreeDLight", "system-color(Canvas)",
            "rgb(1 2 3 4)", "rgb(1 2 3 /)", "rgb(1 2 3/0/0)", "rgb(1,2,3,)", "rgb(1,,3)",
            "rgb(1%, 2, 3)", "rgb(1, 2 3)", "rgb(1 2 3, 1)", "rgb(1,2,3 / 40%)",
            "rgba(1,2,none)", "rgba(1,2,3,none)", "rgb(1. 2 3)", "rgb(1.e2 2 3)",
            "rgb(1 2 nan)", "rgb(inf 0 0)", "rgb(0% 0 0 / none%)", "rgb(0 0 0) trailing",
            "hsl(0,100,50%)", "hsla(none,0%,0%,0)", "hsl(90% 20% 30%)", "hsl(60px 1 2)",
            "hwb(1,2%,3%)", "hwb(1rad 2% 3% / 1deg)", "hwba(0 0 0 / .3)",
            "color(srgb 1 0)", "color(srgb, 0, 0, 0)", "srgb(0 0 0)", "color(display-p4 1 0 0)",
            "color(xyz-d60 0 0 0)", "color(a98-rgb 1 0 0 0)", "color(display-p3 1, 0, 0)",
            "color(prophoto-rgb 10px 0 0)", "color(xyz 0 0 0 /)", "color(rec2020 0 0 1 / 1 / 2)",
            "color(rec2020 NaN 1 1)", "color(xyz-d50 1 1 inf)", "color(xyz-d65 0 0 0 / 1e400)",
            "color(display-p3 1e200 0 0)", "color(xyz 1e308 0 0)", "color(a98-rgb 0 1e400 1)",
            "lab(1, 2, 3)", "lch(1 2 3, .5)", "oklab(.5 0)", "oklch(.5 .1 90 0)",
            "oklab(.5 12deg 0)", "lch(0 0 20%)", "oklch(0 0 3px)", "lab(100 0 0 /)",
            "lab(nan 0 0)", "oklab(1 inf 0)", "lch(0 0 1e400)", "oklch(1 0 0 / 1e400)",
            "lab(50 1e200 0)", "oklch(.5 1e200 0)", "oklab(.5 1e308 0)",
            "lab(from red l a b)", "lch(from blue l c h)", "oklab(from red l a b)", "oklch(from red l c h)",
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
        let inline = declarations("background: COLOR(DISPLAY-P3 .4 50% .6 / 40%) !important")?;
        cascade.apply(inline.as_slice(), Source::Inline);
        assert_eq!(cascade.compute(None).background, Color([95, 128, 156, 102]));
        Ok(())
    }
}
