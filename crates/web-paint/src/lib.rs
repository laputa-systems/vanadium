//! Paint block backgrounds onto an opaque white canvas in tree order.
//!
//! ```
//! # fn draw(tree: &web_dom::Tree<'_>) -> web_dom::Result<()> {
//! let mut styles = web_css::Styles::default();
//! let layout = web_layout::layout(tree, &mut styles, 800, 600)?;
//! let bytes = web_paint::paint(&layout, 800, 600, 1)?;
//! assert_eq!(bytes.as_slice().len(), 800 * 600 * 4);
//! # Ok(())
//! # }
//! ```

use std::cell::Cell;
use web_css::{Border, Color};
use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Result};
use web_layout::{Layout, LayoutBox};

fn over(Color([r, g, b, a]): Color, dst: [u8; 3]) -> [u8; 3] {
    if a == 255 { return [r, g, b]; }
    let alpha = u32::from(a);
    let blend = |src, back| {
        // Store the source in premultiplied bytes before compositing. The
        // destination scale uses eight fractional bits, with 256 meaning one.
        let source = (u32::from(src) * alpha + 127) / 255;
        let destination = u32::from(back) * (256 - alpha) / 256;
        (source + destination) as u8
    };
    [blend(r, dst[0]), blend(g, dst[1]), blend(b, dst[2])]
}

struct Raster<'a> {
    pixels: &'a [Cell<[u8; 3]>],
    width: usize,
    height: usize,
    scale: u32,
    budget: usize,
}

impl Raster<'_> {
    fn fill(&mut self, color: Color, bounds: [f64; 4]) -> Result<()> {
        if color.0[3] == 0 { return Ok(()); }
        let snap = |n: f64, max| ((n * f64::from(self.scale) + 0.5).floor() as usize).min(max);
        let [x, y, right, bottom] = bounds;
        let (x, right) = (snap(x, self.width), snap(right, self.width));
        let (y, bottom) = (snap(y, self.height), snap(bottom, self.height));
        if x >= right || y >= bottom { return Ok(()); }
        self.budget = self.budget.checked_sub((right - x) * (bottom - y)).ok_or(Limit)?;
        for row in y..bottom {
            let start = row * self.width;
            for pixel in &self.pixels[start + x..start + right] {
                pixel.set(over(color, pixel.get()));
            }
        }
        Ok(())
    }

    fn draw(&mut self, rect: &LayoutBox, background: Color, borders: &[Border; 4]) -> Result<()> {
        let widths = borders.map(|b| b.device_width(1));
        for (i, border) in borders.iter().enumerate() {
            if widths[i] * f64::from(self.scale) != border.device_width(self.scale) {
                return Err(Unsupported("scale-dependent border layout"));
            }
            let next = (i + 1) % 4;
            if widths[i] > 0.0 && widths[next] > 0.0 && border.color != borders[next].color {
                return Err(Unsupported("multicolor border join"));
            }
        }
        let [top, right, bottom, left] = widths;
        let (x, y) = (rect.x, rect.y);
        let (end, base) = (x + rect.width, y + rect.height);
        self.fill(background, [x, y, end, base])?;
        self.fill(borders[0].color, [x, y, end, y + top])?;
        self.fill(borders[1].color, [end - right, y + top, end, base - bottom])?;
        self.fill(borders[2].color, [x, base - bottom, end, base])?;
        self.fill(borders[3].color, [x, y + top, x + left, base - bottom])
    }
}

/// Snap edges to the device pixel grid and clip to the viewport. Bound both
/// the allocation and total number of source pixels blended, including overdraw.
///
/// # Errors
/// Returns a limit for zero or oversized canvases and excessive overdraw.
/// Rejects multicolor joins and scales that would change border layout.
pub fn paint(layout: &Layout, width: u32, height: u32, scale: u32) -> Result<Buf<u8>> {
    let width = width.checked_mul(scale).ok_or(Limit)? as usize;
    let height = height.checked_mul(scale).ok_or(Limit)? as usize;
    let count = width.checked_mul(height).ok_or(Limit)?;
    if count == 0 || count > 2 << 20 { return Err(Limit); }
    let mut pixels = Buf::new();
    let canvas = over(layout.canvas(), [255; 3]);
    for _ in 0..count { pixels.push(Cell::new(canvas)); }
    let mut raster = Raster { pixels: pixels.as_slice(), width, height, scale, budget: 32 << 20 };
    for ((rect, color), borders) in layout.backgrounds().zip(layout.borders()) {
        raster.draw(rect, color, borders)?;
    }
    let mut output = Buf::new();
    for pixel in pixels.as_slice() {
        for channel in pixel.get() { output.push(channel); }
        output.push(255);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLUE: Color = Color([0, 0, 255, 255]);
    const RED: Color = Color([255, 0, 0, 255]);
    const BLACK: Color = Color([0, 0, 0, 255]);

    fn square(x: f64, y: f64, size: f64) -> LayoutBox {
        LayoutBox { node: 1, x, y, width: size, height: size }
    }

    #[test]
    fn translucent_corners_blend_once_over_the_background_before_children() -> Result<()> {
        let pixels = [const { Cell::new([255; 3]) }; 16];
        let mut raster = Raster { pixels: &pixels, width: 4, height: 4, scale: 1, budget: 29 };
        let edge = Border { width: 1., color: Color([255, 0, 0, 128]) };
        raster.draw(&square(0., 0., 4.), BLUE, &[edge; 4])?;
        for (i, pixel) in pixels.iter().enumerate() {
            let expected = if matches!(i, 5 | 6 | 9 | 10) { [0, 0, 255] } else { [128, 0, 127] };
            assert_eq!(pixel.get(), expected, "pixel {i}");
        }
        raster.draw(&square(0., 0., 1.), BLACK, &[Border::default(); 4])?;
        assert_eq!(pixels[0].get(), [0; 3]);
        assert_eq!(raster.budget, 0);
        assert_eq!(raster.draw(&square(0., 0., 1.), RED, &[Border::default(); 4]), Err(Limit));
        Ok(())
    }

    #[test]
    fn scaled_clipping_preserves_the_unclipped_inner_edges() -> Result<()> {
        let pixels = [const { Cell::new([255; 3]) }; 36];
        let mut raster = Raster { pixels: &pixels, width: 6, height: 6, scale: 2, budget: 56 };
        let edge = Border { width: 1., color: RED };
        raster.draw(&square(-1., -1., 4.), BLUE, &[edge; 4])?;
        for (i, pixel) in pixels.iter().enumerate() {
            let expected = if i % 6 < 4 && i / 6 < 4 { [0, 0, 255] } else { [255, 0, 0] };
            assert_eq!(pixel.get(), expected, "pixel {i}");
        }
        assert_eq!(raster.budget, 0);
        Ok(())
    }

    #[test]
    fn only_adjacent_edges_need_matching_colors() -> Result<()> {
        let pixels = [const { Cell::new([255; 3]) }; 16];
        let mut raster = Raster { pixels: &pixels, width: 4, height: 4, scale: 1, budget: 8 };
        let top = Border { width: 1., color: RED };
        let bottom = Border { width: 1., color: BLUE };
        let none = Border::default();
        let rect = square(0., 0., 4.);
        assert_eq!(raster.draw(&rect, BLACK, &[top, bottom, none, none]), Err(Unsupported("multicolor border join")));
        raster.draw(&rect, Color::default(), &[top, none, bottom, none])?;
        assert_eq!(pixels[0].get(), [255, 0, 0]);
        assert_eq!(pixels[4].get(), [255; 3]);
        assert_eq!(pixels[15].get(), [0, 0, 255]);
        assert_eq!(raster.budget, 0);
        Ok(())
    }

    #[test]
    fn reject_a_scale_that_changes_the_already_laid_out_width() {
        let pixels = [const { Cell::new([255; 3]) }; 16];
        let mut raster = Raster { pixels: &pixels, width: 4, height: 4, scale: 2, budget: 32 };
        let edge = Border { width: 0.5, color: RED };
        assert_eq!(raster.draw(&square(0., 0., 2.), BLUE, &[edge; 4]), Err(Unsupported("scale-dependent border layout")));
        assert!(pixels.iter().all(|p| p.get() == [255; 3]));
    }
}
