mod calc;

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
    /// A percentage term, even a cancelled one, requires a definite basis.
    Calc { px: f64, percent: f64, nonnegative: bool },
}

impl Length {
    /// An indefinite basis makes a percentage height behave like auto.
    pub fn resolve(self, basis: Option<f64>) -> Option<f64> {
        match self {
            Self::Auto => None,
            Self::Px(n) => Some(n),
            Self::Percent(n) => basis.map(|base| base * n / 100.),
            Self::Calc { px, percent, nonnegative } => {
                let value = px + basis? * percent / 100.;
                Some(if nonnegative { value.max(0.) } else { value })
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum LengthKind {
    Size,
    Maximum,
    Margin,
    Padding,
}

pub(super) fn length(text: &str, kind: LengthKind) -> Result<Length> {
    if text == "auto" && matches!(kind, LengthKind::Size | LengthKind::Margin) {
        return Ok(Length::Auto);
    }
    calc::parse(text, kind)
}
