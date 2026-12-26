mod calc;

use web_dom::Result;

pub(super) const DEFAULT_FONT_SIZE: f64 = 16.0;

/// CSS viewport dimensions in horizontal writing mode. The page host
/// supplies a single fixed viewport with no retracting browser controls.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Distance {
    px: f64,
    viewport: [f64; 4],
}

impl Distance {
    pub(super) fn px(px: f64) -> Self { Self { px, ..Self::default() } }

    pub(super) fn compute(self, viewport: Viewport) -> f64 {
        let w = f64::from(viewport.width);
        let h = f64::from(viewport.height);
        let [vw, vh, vmin, vmax] = self.viewport;
        self.px + (w * vw + h * vh + w.min(h) * vmin + w.max(h) * vmax) / 100.
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum SpecifiedLength {
    Auto,
    Length(Distance),
    Percent(f64),
    Calc { distance: Distance, percent: f64 },
}

impl SpecifiedLength {
    pub(super) fn compute(self, viewport: Viewport, kind: LengthKind) -> Length {
        let nonnegative = !matches!(kind, LengthKind::Margin);
        match self {
            Self::Auto => Length::Auto,
            Self::Length(distance) => {
                let px = distance.compute(viewport);
                Length::Px(if nonnegative { px.max(0.) } else { px })
            }
            Self::Percent(n) => Length::Percent(n),
            Self::Calc { distance, percent } => Length::Calc { px: distance.compute(viewport), percent, nonnegative },
        }
    }
}

/// sRGB components and straight alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Color(pub [u8; 4]);

/// Computed dimensions before the containing block is known.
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

pub(super) fn length(text: &str, kind: LengthKind) -> Result<SpecifiedLength> {
    if text == "auto" && matches!(kind, LengthKind::Size | LengthKind::Margin) {
        return Ok(SpecifiedLength::Auto);
    }
    calc::parse(text, kind)
}
