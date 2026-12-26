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
use web_css::Color;
use web_dom::Error::Limit;
use web_dom::{Buf, Result};
use web_layout::Layout;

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

/// Snap edges to the device pixel grid and clip to the viewport. Bound both
/// the allocation and total number of source pixels blended, including overdraw.
///
/// # Errors
/// Returns a limit for zero or oversized canvases and excessive overdraw.
pub fn paint(layout: &Layout, width: u32, height: u32, scale: u32) -> Result<Buf<u8>> {
    let width = width.checked_mul(scale).ok_or(Limit)? as usize;
    let height = height.checked_mul(scale).ok_or(Limit)? as usize;
    let count = width.checked_mul(height).ok_or(Limit)?;
    if count == 0 || count > 2 << 20 { return Err(Limit); }
    let mut budget = 32usize << 20;
    let mut pixels = Buf::new();
    let canvas = over(layout.canvas(), [255; 3]);
    for _ in 0..count { pixels.push(Cell::new(canvas)); }
    let snap = |n: f64, max| ((n * f64::from(scale) + 0.5).floor() as usize).min(max);
    for (rect, color) in layout.backgrounds() {
        if color.0[3] == 0 { continue; }
        let x = snap(rect.x, width);
        let y = snap(rect.y, height);
        let right = snap(rect.x + rect.width, width);
        let bottom = snap(rect.y + rect.height, height);
        if x == right || y == bottom { continue; }
        budget = budget.checked_sub((right - x) * (bottom - y)).ok_or(Limit)?;
        for row in y..bottom {
            let start = row * width;
            for pixel in &pixels.as_slice()[start + x..start + right] {
                pixel.set(over(color, pixel.get()));
            }
        }
    }
    let mut output = Buf::new();
    for pixel in pixels.as_slice() {
        for channel in pixel.get() { output.push(channel); }
        output.push(255);
    }
    Ok(output)
}
