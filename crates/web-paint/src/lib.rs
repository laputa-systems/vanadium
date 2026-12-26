//! Paint block backgrounds, borders and text onto an opaque white canvas.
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

mod ink;

use std::cell::{Cell, LazyCell};
use web_css::{Border, Color};
use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Result};
use web_layout::{Layout, LayoutBox, PositionedGlyph};

/// Tightly packed, row-major grayscale coverage before contrast and gamma correction.
/// Left and top are signed pixel offsets from the integer origin, positive
/// right and down.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Mask<'a> {
    pub left: i16,
    pub top: i16,
    pub width: u16,
    pub height: u16,
    pub coverage: &'a [u8],
}

/// Coverage from the same font used to lay out the text. Must not run script.
pub trait Masks {
    /// Rasterize at a horizontal offset of `quarter_x` quarters (0 through 3).
    ///
    /// # Errors
    /// Reject missing or unsupported glyphs.
    fn mask(&mut self, id: u32, quarter_x: u8) -> Result<Mask<'_>>;
}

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
    fn text(&mut self, glyphs: &[PositionedGlyph], masks: Option<&mut dyn Masks>) -> Result<()> {
        if glyphs.is_empty() { return Ok(()); }
        if self.scale != 1 { return Err(Unsupported("scaled text")); }
        let masks = masks.ok_or(Unsupported("glyph masks"))?;
        let curves = ink::Curves::default();
        for glyph in glyphs {
            let Color([r, g, b, a]) = glyph.color;
            if a == 0 { continue; }
            let quarters = (glyph.x * 4. + 0.5).floor() as i64;
            let mask = masks.mask(glyph.id, quarters.rem_euclid(4) as u8)?;
            let x = quarters.div_euclid(4) + i64::from(mask.left);
            let y = (glyph.y + 0.5).floor() as i64 + i64::from(mask.top);
            let width = usize::from(mask.width);
            let len = width * usize::from(mask.height);
            if len != mask.coverage.len() { return Err(Limit); }
            self.budget = self.budget.checked_sub(len).ok_or(Limit)?;
            if len == 0 { continue; }
            // Select a table once per glyph, only if a partial pixel is visible.
            let curve = LazyCell::new(|| curves.for_color(glyph.color));
            for (row, bytes) in mask.coverage.chunks_exact(width).enumerate() {
                let dy = (y + row as i64) as usize;
                if dy >= self.height { continue; }
                for (col, &coverage) in bytes.iter().enumerate() {
                    let dx = (x + col as i64) as usize;
                    if dx >= self.width || coverage == 0 { continue; }
                    let pixel = &self.pixels[dy * self.width + dx];
                    let coverage = if coverage == 255 { 255 } else { curve[usize::from(coverage)] };
                    let alpha = ((u16::from(a) * u16::from(coverage) + 127) / 255) as u8;
                    pixel.set(over(Color([r, g, b, alpha]), pixel.get()));
                }
            }
        }
        Ok(())
    }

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

    fn draw(&mut self, rect: &LayoutBox, background: Color, insets: [f64; 4], borders: &[Border; 4]) -> Result<()> {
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
        let (x, y) = (rect.x, rect.y);
        let (end, base) = (x + rect.width, y + rect.height);
        let [top, right, bottom, left] = insets;
        self.fill(background, [x + left, y + top, end - right, base - bottom])?;
        let [top, right, bottom, left] = widths;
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
/// Rejects text, multicolor joins and scales that would change border layout.
pub fn paint(layout: &Layout, width: u32, height: u32, scale: u32) -> Result<Buf<u8>> {
    render(layout, width, height, scale, None)
}

/// Paint in-flow block backgrounds and borders, then their text foregrounds.
///
/// ```
/// # fn draw(frame: &web_layout::Layout, masks: &mut dyn web_paint::Masks) -> web_dom::Result<()> {
/// let bytes = web_paint::paint_with_masks(frame, 800, 600, 1, masks)?;
/// assert_eq!(bytes.as_slice().len(), 800 * 600 * 4);
/// # Ok(())
/// # }
/// ```
///
/// # Errors
/// Rejects unsupported rendering (including text at scales other than one),
/// malformed masks, excessive canvas size and overdraw.
pub fn paint_with_masks(
    layout: &Layout, width: u32, height: u32, scale: u32, masks: &mut dyn Masks,
) -> Result<Buf<u8>> {
    render(layout, width, height, scale, Some(masks))
}

fn render(
    layout: &Layout, width: u32, height: u32, scale: u32, masks: Option<&mut dyn Masks>,
) -> Result<Buf<u8>> {
    let width = width.checked_mul(scale).ok_or(Limit)? as usize;
    let height = height.checked_mul(scale).ok_or(Limit)? as usize;
    let count = width.checked_mul(height).ok_or(Limit)?;
    if count == 0 || count > 2 << 20 { return Err(Limit); }
    let mut pixels = Buf::new();
    let canvas = over(layout.canvas(), [255; 3]);
    for _ in 0..count { pixels.push(Cell::new(canvas)); }
    let mut raster = Raster { pixels: pixels.as_slice(), width, height, scale, budget: 32 << 20 };
    let backgrounds = layout.backgrounds().zip(layout.background_insets());
    for (((rect, color), &insets), borders) in backgrounds.zip(layout.borders()) {
        raster.draw(rect, color, insets, borders)?;
    }
    raster.text(layout.glyphs(), masks)?;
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

    struct Face(Mask<'static>);

    impl Masks for Face {
        fn mask(&mut self, id: u32, quarter_x: u8) -> Result<Mask<'_>> {
            assert_eq!((id, quarter_x), (9, 3));
            Ok(self.0)
        }
    }

    #[test]
    fn clipped_masks_blend_coverage_and_foreground_opacity_in_order() -> Result<()> {
        let pixels = [const { Cell::new([255; 3]) }; 4];
        let mut raster = Raster { pixels: &pixels, width: 2, height: 2, scale: 1, budget: 28 };
        raster.draw(&square(0., 0., 2.), BLUE, [0.; 4], &[Border::default(); 4])?;
        let mut face = Face(Mask {
            left: 0, top: -2, width: 4, height: 3,
            coverage: &[255, 255, 255, 255, 255, 255, 128, 255, 255, 0, 255, 255],
        });
        let red = PositionedGlyph { id: 9, x: -0.3, y: 0.75, color: RED };
        let darken = PositionedGlyph { color: Color([0, 0, 0, 128]), ..red };
        raster.text(&[red, darken], Some(&mut face))?;
        assert_eq!(pixels[0].get(), [127, 0, 0]);
        // Half coverage becomes 129 for red and 125 for black. Applying
        // black's opacity last gives alpha 63 over (129, 0, 126).
        assert_eq!(pixels[1].get(), [97, 0, 94]);
        assert_eq!(pixels[2].get(), [0, 0, 255]);
        assert_eq!(pixels[3].get(), [127, 0, 0]);
        assert_eq!(raster.budget, 0);
        assert_eq!(raster.text(&[red], Some(&mut face)), Err(Limit));
        Ok(())
    }

    #[test]
    fn text_requires_scale_one_and_a_complete_mask() {
        let pixels = [Cell::new([255; 3])];
        let mut raster = Raster { pixels: &pixels, width: 1, height: 1, scale: 1, budget: 8 };
        let glyphs = [PositionedGlyph { id: 9, x: 0.75, y: 0., color: BLACK }];
        let mut face = Face(Mask { left: 0, top: 0, width: 2, height: 1, coverage: &[255] });
        assert_eq!(raster.text(&glyphs, None), Err(Unsupported("glyph masks")));
        assert_eq!(raster.text(&glyphs, Some(&mut face)), Err(Limit));
        raster.scale = 2;
        assert_eq!(raster.text(&glyphs, Some(&mut face)), Err(Unsupported("scaled text")));
        assert_eq!(pixels[0].get(), [255; 3]);
    }

    fn square(x: f64, y: f64, size: f64) -> LayoutBox {
        LayoutBox { node: 1, x, y, width: size, height: size }
    }

    #[test]
    fn padding_clip_keeps_the_fill_out_from_under_translucent_borders() -> Result<()> {
        let pixels = [const { Cell::new([255; 3]) }; 16];
        let mut raster = Raster { pixels: &pixels, width: 4, height: 4, scale: 1, budget: 16 };
        let edge = Border { width: 1., color: Color([255, 0, 0, 128]) };
        raster.draw(&square(0., 0., 4.), BLUE, [1.; 4], &[edge; 4])?;
        for (i, pixel) in pixels.iter().enumerate() {
            let expected = if matches!(i, 5 | 6 | 9 | 10) { [0, 0, 255] } else { [255, 127, 127] };
            assert_eq!(pixel.get(), expected, "pixel {i}");
        }
        assert_eq!(raster.budget, 0);
        Ok(())
    }

    #[test]
    fn fractional_clip_edges_snap_after_scaling_and_before_viewport_clipping() -> Result<()> {
        let pixels = [const { Cell::new([255; 3]) }; 64];
        let mut raster = Raster { pixels: &pixels, width: 8, height: 8, scale: 2, budget: 25 };
        let rect = square(-0.75, 0.25, 4.);
        let borders = [Border::default(); 4];
        raster.draw(&rect, RED, [0., 2., 0., 2.], &borders)?;
        raster.draw(&rect, BLUE, [0.5, 1., 1., 0.25], &borders)?;
        for (i, pixel) in pixels.iter().enumerate() {
            let expected = if i % 8 < 5 && (2..7).contains(&(i / 8)) { [0, 0, 255] } else { [255; 3] };
            assert_eq!(pixel.get(), expected, "pixel {i}");
        }
        assert_eq!(raster.budget, 0);
        Ok(())
    }

    #[test]
    fn translucent_corners_blend_once_over_the_background_before_children() -> Result<()> {
        let pixels = [const { Cell::new([255; 3]) }; 16];
        let mut raster = Raster { pixels: &pixels, width: 4, height: 4, scale: 1, budget: 29 };
        let edge = Border { width: 1., color: Color([255, 0, 0, 128]) };
        raster.draw(&square(0., 0., 4.), BLUE, [0.; 4], &[edge; 4])?;
        for (i, pixel) in pixels.iter().enumerate() {
            let expected = if matches!(i, 5 | 6 | 9 | 10) { [0, 0, 255] } else { [128, 0, 127] };
            assert_eq!(pixel.get(), expected, "pixel {i}");
        }
        raster.draw(&square(0., 0., 1.), BLACK, [0.; 4], &[Border::default(); 4])?;
        assert_eq!(pixels[0].get(), [0; 3]);
        assert_eq!(raster.budget, 0);
        assert_eq!(raster.draw(&square(0., 0., 1.), RED, [0.; 4], &[Border::default(); 4]), Err(Limit));
        Ok(())
    }

    #[test]
    fn scaled_clipping_preserves_the_unclipped_inner_edges() -> Result<()> {
        let pixels = [const { Cell::new([255; 3]) }; 36];
        let mut raster = Raster { pixels: &pixels, width: 6, height: 6, scale: 2, budget: 56 };
        let edge = Border { width: 1., color: RED };
        raster.draw(&square(-1., -1., 4.), BLUE, [0.; 4], &[edge; 4])?;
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
        assert_eq!(raster.draw(&rect, BLACK, [0.; 4], &[top, bottom, none, none]), Err(Unsupported("multicolor border join")));
        raster.draw(&rect, Color::default(), [0.; 4], &[top, none, bottom, none])?;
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
        assert_eq!(raster.draw(&square(0., 0., 2.), BLUE, [0.; 4], &[edge; 4]), Err(Unsupported("scale-dependent border layout")));
        assert!(pixels.iter().all(|p| p.get() == [255; 3]));
    }
}
