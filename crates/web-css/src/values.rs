use web_dom::Error::Unsupported;
use web_dom::Result;

/// sRGB components and straight alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Color(pub [u8; 4]);

/// Specified dimensions before the containing block is known.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Length {
    #[default]
    Auto,
    Px(f64),
    Percent(f64),
}

impl Length {
    /// An indefinite basis makes a percentage height behave like auto.
    pub fn resolve(self, basis: Option<f64>) -> Option<f64> {
        match self {
            Self::Auto => None,
            Self::Px(n) => Some(n),
            Self::Percent(n) => basis.map(|base| base * n / 100.),
        }
    }
}

pub(super) fn length(text: &str, auto: bool, negative: bool) -> Result<Length> {
    let error = Unsupported("CSS length");
    if text == "auto" && auto { return Ok(Length::Auto); }
    let number = text.strip_suffix("px").or_else(|| text.strip_suffix('%')).unwrap_or(text);
    let n = number.parse::<f64>().map_err(|_| error)?;
    if !n.is_finite() || n.abs() > 1_000_000. || (!negative && n < 0.) || number.ends_with('.') {
        return Err(error);
    }
    if text.ends_with('%') {
        Ok(Length::Percent(n))
    } else if text.ends_with("px") || n == 0. {
        Ok(Length::Px(n))
    } else {
        Err(error)
    }
}

fn rgb(text: &str, alpha: bool) -> Result<Color> {
    let error = Unsupported("CSS rgb()");
    let mut parts = text.strip_suffix(')').ok_or(error)?.split(',');
    let mut color = [255; 4];
    for channel in &mut color[..3] {
        *channel = parts.next().ok_or(error)?.trim_ascii().parse().map_err(|_| error)?;
    }
    if alpha {
        let a = parts.next().ok_or(error)?.trim_ascii().parse::<f64>().map_err(|_| error)?;
        if !(0.0..=1.0).contains(&a) { return Err(error); }
        color[3] = (a * 255.).round() as u8;
    }
    if parts.next().is_some() { return Err(error); }
    Ok(Color(color))
}

pub(super) fn color(text: &str) -> Result<Color> {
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
    if let Some(rest) = text.strip_prefix("rgb(") { return rgb(rest, false); }
    if let Some(rest) = text.strip_prefix("rgba(") { return rgb(rest, true); }
    let packed: u32 = match text {
        "transparent" => return Ok(Color::default()),
        "black" => 0,
        "silver" => 0xc0c0c0,
        "gray" | "grey" => 0x808080,
        "white" => 0xffffff,
        "maroon" => 0x800000,
        "red" => 0xff0000,
        "purple" => 0x800080,
        "fuchsia" | "magenta" => 0xff00ff,
        "green" => 0x008000,
        "lime" => 0x00ff00,
        "olive" => 0x808000,
        "yellow" => 0xffff00,
        "navy" => 0x000080,
        "blue" => 0x0000ff,
        "teal" => 0x008080,
        "aqua" | "cyan" => 0x00ffff,
        "orange" => 0xffa500,
        "rebeccapurple" => 0x663399,
        _ => return Err(error),
    };
    let [_, r, g, b] = packed.to_be_bytes();
    Ok(Color([r, g, b, 255]))
}
