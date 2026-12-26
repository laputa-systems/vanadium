//! Grayscale mask correction for Chromium's Skia profile (aa789d9bd566).
//! See SkScalerContext's luminance key and SkMaskGamma's correcting tables.

use std::cell::OnceCell;
use web_css::Color;

const GAMMA: f32 = 76.0 / 64.0;
const CONTRAST: f32 = 51.0 / 255.0;

// Fill a byte by repeating a three-bit code from the high end.
fn expand(code: u8) -> u8 {
    (code << 5) | (code << 2) | (code >> 1)
}

fn band(Color([r, g, b, _]): Color) -> u8 {
    // RGB is reduced before luminance, then the grayscale mask key is
    // reduced again. The weights sum to 256, so the sum fits in u16.
    let channel = |c: u8| u16::from(expand(c >> 5));
    let weighted = 54 * channel(r) + 183 * channel(g) + 19 * channel(b);
    let luminance = (weighted >> 8) as u8;
    luminance >> 5
}

fn correction(band: u8) -> [u8; 256] {
    // Estimate the background by inverting the quantized foreground.
    // None of the eight levels is mid-gray, so the inverse blend is stable.
    let foreground = f32::from(expand(band)) / 255.0;
    let background = 1.0 - foreground;
    let linear_fg = foreground.powf(GAMMA);
    let linear_bg = background.powf(GAMMA);
    let boost = CONTRAST * linear_bg;
    std::array::from_fn(|index| {
        let raw = index as f32 / 255.0;
        let alpha = raw + (1.0 - raw) * boost * raw;
        let intensity = (linear_fg * alpha + linear_bg * (1.0 - alpha)).powf(GAMMA.recip());
        // Convert the linear-light result back to a mask for byte blending.
        let coverage = (intensity - background) / (foreground - background);
        (255.0 * coverage).round() as u8
    })
}

#[derive(Default)]
pub(super) struct Curves([OnceCell<[u8; 256]>; 8]);

impl Curves {
    pub(super) fn for_color(&self, color: Color) -> &[u8; 256] {
        let key = band(color);
        self.0[usize::from(key)].get_or_init(|| correction(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_is_quantized_before_luminance_and_alpha_does_not_choose_the_curve() {
        // Both ends of each channel bin must produce the same key. Using
        // the original RGB bytes for the weighted average crosses boundaries.
        let levels = [0, 36, 73, 109, 146, 182, 219, 255];
        for (r, red) in levels.into_iter().enumerate() {
            for (g, green) in levels.into_iter().enumerate() {
                for (b, blue) in levels.into_iter().enumerate() {
                    let expected = (54 * red + 183 * green + 19 * blue) / 8192;
                    for low in [0, 31] {
                        let color = Color([r as u8 * 32 + low, g as u8 * 32 + low, b as u8 * 32 + low, low]);
                        assert_eq!(i32::from(band(color)), expected, "{color:?}");
                    }
                }
            }
        }
        let curves = Curves::default();
        let red = curves.for_color(Color([255, 0, 0, 255]));
        assert!(std::ptr::eq(red, curves.for_color(Color([224, 31, 31, 128]))));
        assert_eq!(curves.0.iter().filter(|cell| cell.get().is_some()).count(), 1);
    }

    #[test]
    fn all_coverage_bytes_match_the_double_precision_blend() {
        let curves = Curves::default();
        for level in [0, 36, 73, 109, 146, 182, 219, 255] {
            let table = curves.for_color(Color([level, level, level, 255]));
            let foreground = f64::from(level) / 255.0;
            let background = 1.0 - foreground;
            let linear = |v: f64| v.powf(1.1875);
            for (raw, &actual) in table.iter().enumerate() {
                let opacity = raw as f64 / 255.0;
                let adjusted = opacity * (1.0 + 0.2 * linear(background) * (1.0 - opacity));
                let desired = linear(background) + adjusted * (linear(foreground) - linear(background));
                let expected = (desired.powf(1.0 / 1.1875) - background) / (foreground - background);
                assert_eq!(actual, (255.0 * expected).round() as u8, "level {level}, raw {raw}");
            }
        }
    }
}
