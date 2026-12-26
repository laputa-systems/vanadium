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
