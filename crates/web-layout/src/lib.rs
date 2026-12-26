//! Normal flow for a horizontal, left-to-right tree of block boxes.
//! Widths flow down the tree. Heights and adjoining margins flow back up.
//!
//! ```
//! # fn update(tree: &web_dom::Tree<'_>) -> web_dom::Result<()> {
//! let mut styles = web_css::Styles::default();
//! let layout = web_layout::layout(tree, &mut styles, 800, 600)?;
//! for rect in layout.boxes() {
//!     assert!(rect.width >= 0.);
//! }
//! # Ok(())
//! # }
//! ```

use std::cell::Cell;
use web_css::{Border, Color, Length, Style, Styles};
use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Data, Result, Tree};

mod lines;
use lines::Lines;
#[doc(inline)]
pub use lines::{Font, Glyph, Metrics, PositionedGlyph};

/// One border box in CSS pixels relative to the viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutBox {
    pub node: u64,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The geometry and backgrounds of one update, in document order.
#[derive(Debug)]
pub struct Layout {
    boxes: Buf<LayoutBox>,
    colors: Buf<Color>,
    borders: Buf<[Border; 4]>,
    glyphs: Buf<PositionedGlyph>,
    canvas: Color,
}

impl Layout {
    /// All generated boxes, including the root and body.
    pub fn boxes(&self) -> &[LayoutBox] { self.boxes.as_slice() }

    /// Pair each box with its background after propagation to the canvas.
    pub fn backgrounds(&self) -> impl Iterator<Item = (&LayoutBox, Color)> {
        self.boxes().iter().zip(self.colors.as_slice().iter().copied())
    }

    /// Border edges in box order, clockwise from the top.
    pub fn borders(&self) -> &[[Border; 4]] { self.borders.as_slice() }

    /// Text foregrounds in document order.
    pub fn glyphs(&self) -> &[PositionedGlyph] { self.glyphs.as_slice() }

    /// The root or propagated body background for the entire viewport.
    pub fn canvas(&self) -> Color { self.canvas }
}

/// A collapsed margin keeps the largest positive and most negative components.
#[derive(Clone, Copy, Debug, Default)]
struct Margin { positive: f64, negative: f64 }

impl Margin {
    fn new(n: f64) -> Self { Self { positive: n.max(0.), negative: n.min(0.) } }

    fn join(self, other: Self) -> Self {
        Self { positive: self.positive.max(other.positive), negative: self.negative.min(other.negative) }
    }

    fn size(self) -> f64 { self.positive + self.negative }
}

#[derive(Clone, Copy, Debug)]
struct Block {
    rect: LayoutBox,
    background: Color,
    color: Color,
    borders: [Border; 4],
    content_x: f64,
    content_width: f64,
    definite_height: Option<f64>,
    before: Margin,
    after: Margin,
    top: f64,
    bottom: f64,
    through: bool,
    paragraph: Option<usize>,
    italic: bool,
}

fn bounded(n: f64) -> Result<f64> {
    if n.abs() <= 16_000_000. { Ok(n) } else { Err(Limit) }
}

// Resolve each used length on the layout grid before combining box edges.
// Truncation also applies to negative margins and split auto margins.
fn used(n: f64) -> f64 { (n * 64.).trunc() / 64. }

impl Block {
    fn new(i: usize, style: Style, x: f64, width: f64, height: Option<f64>) -> Result<Self> {
        let edge = |length: Length| used(length.resolve(Some(width)).unwrap_or(0.));
        let [top, right, bottom, left] = std::array::from_fn(|i| {
            edge(style.padding[i]) + style.border[i].device_width(1)
        });
        let [before, end, after, start] = style.margin.map(edge);
        let specified = style.width.resolve(Some(width)).map(used);
        let inner = match specified {
            Some(n) if style.border_box => n - left - right,
            Some(n) => n,
            None => width - start - end - left - right,
        }.max(0.);
        let extra = (width - inner - left - right - start - end).max(0.);
        let offset = match (specified, style.margin[3], style.margin[1]) {
            (Some(_), Length::Auto, Length::Auto) => used(extra / 2.),
            (Some(_), Length::Auto, _) => extra,
            _ => start,
        };
        let definite_height = style.height.resolve(height).map(used).map(|h| {
            if style.border_box { (h - top - bottom).max(0.) } else { h }
        });
        let rect = LayoutBox {
            node: i as u64,
            x: bounded(x + offset)?,
            y: 0.,
            width: bounded(inner + left + right)?,
            height: 0.,
        };
        Ok(Self {
            rect, background: style.background, color: style.color, borders: style.border,
            content_x: rect.x + left, content_width: inner,
            definite_height, before: Margin::new(before), after: Margin::new(after),
            top, bottom, through: false,
            paragraph: None, italic: false,
        })
    }

    fn stack(&mut self, arena: &[Cell<Option<Self>>], tree: &Tree<'_>, root: bool, lines: &mut Lines<'_>) -> Result<()> {
        let i = self.rect.node as usize;
        let mut text = String::new();
        let mut has_blocks = false;
        let mut cursor = self.top;
        let mut pending = Margin::default();
        let mut adjoining_top = !root && self.top == 0.;
        let mut empty = true;
        let mut j = i + 1;
        let end = tree.node(i)?.end();
        // Every step skips one complete child subtree. Verify its range
        // before advancing so each edge is visited at most once.
        while j < end {
            let node = tree.node(j)?;
            if node.parent() != Some(i) || node.end() <= j || node.end() > end { return Err(Limit); }
            let entry = arena.get(j).ok_or(Limit)?;
            if let Some(mut child) = entry.get() {
                has_blocks = true;
                pending = pending.join(child.before);
                if adjoining_top {
                    self.before = self.before.join(pending);
                    pending = Margin::default();
                }
                child.rect.y = cursor + pending.size();
                if !child.through {
                    cursor = child.rect.y + child.rect.height;
                    pending = child.after;
                    adjoining_top = false;
                    empty = false;
                }
                entry.set(Some(child));
            } else if let Data::Text(fragment) = &*node.data() {
                lines.append(&mut text, fragment)?;
            }
            j = node.end();
        }
        self.paragraph = lines.format(&text, self.content_width, self.color)?;
        if let Some(index) = self.paragraph {
            if has_blocks { return Err(Unsupported("mixed block and inline layout")); }
            if self.italic { return Err(Unsupported("italic text")); }
            cursor += lines.paragraphs.as_slice().get(index).ok_or(Limit)?.height;
            empty = false;
        }
        self.through = !root && empty && self.top == 0. && self.bottom == 0.
            && self.definite_height.unwrap_or(0.) == 0.;
        if self.through {
            self.before = self.before.join(self.after);
            self.after = self.before;
        } else if !root && self.bottom == 0. && self.definite_height.is_none() {
            self.after = self.after.join(pending);
        } else {
            cursor += pending.size();
        }
        let height = self.definite_height.unwrap_or((cursor - self.top).max(0.));
        self.rect.height = bounded(self.top + height + self.bottom)?;
        Ok(())
    }
}

// The cascade currently has block defaults only. Visibility alone cannot
// turn inline content or a list item into a normal flow block.
fn check_block(tag: &str) -> Result<()> {
    match tag {
        "html" | "body" | "div" | "p" | "section" | "article" | "header" | "footer"
            | "main" | "aside" | "nav" | "address" | "search" | "figcaption" | "hgroup" => Ok(()),
        "ol" | "ul" | "li" | "menu" | "dir" => Err(Unsupported("list layout")),
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "hr" | "blockquote" | "figure"
            | "pre" | "listing" | "dl" | "dt" | "dd" | "center" => Err(Unsupported("element default style")),
        _ => Err(Unsupported("inline layout")),
    }
}

/// Rebuild all boxes together. A visible text run requires a line formatter.
///
/// # Errors
/// Rejects unsupported style, text or scrolling and geometry outside the layout budget.
pub fn layout(tree: &Tree<'_>, styles: &mut Styles, width: u32, height: u32) -> Result<Layout> {
    rebuild(tree, styles, width, height, None)
}

/// Lay out leaf blocks of simple left-to-right text using the default font.
///
/// ```
/// # fn update(tree: &web_dom::Tree<'_>, font: &mut dyn web_layout::Font) -> web_dom::Result<()> {
/// let mut styles = web_css::Styles::default();
/// let frame = web_layout::layout_with_font(tree, &mut styles, 800, 600, font)?;
/// assert!(frame.glyphs().iter().all(|g| g.x.is_finite() && g.y.is_finite()));
/// # Ok(())
/// # }
/// ```
///
/// # Errors
/// Rejects unsupported layout, invalid font data, excessive work and scrolling.
pub fn layout_with_font(
    tree: &Tree<'_>, styles: &mut Styles, width: u32, height: u32, font: &mut dyn Font,
) -> Result<Layout> {
    rebuild(tree, styles, width, height, Some(font))
}

fn rebuild(
    tree: &Tree<'_>, styles: &mut Styles, width: u32, height: u32, font: Option<&mut dyn Font>,
) -> Result<Layout> {
    let mut lines = Lines::new(font);
    styles.begin_layout();
    let mut blocks: Buf<Cell<Option<Block>>> = Buf::new();
    let mut canvas = Color::default();
    let mut root = 0;
    let count = tree.count();
    if tree.current() != 0 || tree.node(0)?.end() != count { return Err(Limit); }
    for i in 0..count {
        let node = tree.node(i)?;
        if node.end() <= i || node.end() > count { return Err(Limit); }
        let parent = match node.parent() {
            None if i == 0 => 0,
            Some(parent) if parent < i => parent,
            _ => return Err(Limit),
        };
        let parent_block = if parent == 0 {
            None
        } else {
            blocks.as_slice().get(parent).ok_or(Limit)?.get()
        };
        let style = styles.resolve(tree, i, parent_block.map(|p| p.color))?;
        let container = if parent == 0 {
            Some((0., f64::from(width), Some(f64::from(height))))
        } else {
            parent_block.map(|p| (p.content_x, p.content_width, p.definite_height))
        };
        let mut result = None;
        if let Some((x, w, h)) = container {
            match &*node.data() {
                Data::Text(text) if parent == 0 && text.split_ascii_whitespace().next().is_some() => {
                    return Err(Unsupported("text layout"));
                }
                Data::Element(element) => {
                    let style = style.ok_or(Limit)?;
                    if style.visible {
                        check_block(&element.tag)?;
                        let mut block = Block::new(i, style, x, w, h)?;
                        block.italic = element.tag == "address" || parent_block.is_some_and(|p| p.italic);
                        if element.tag == "html" { root = i; }
                        if i == root || (element.tag == "body" && canvas.0[3] == 0) {
                            canvas = block.background;
                            block.background = Color::default();
                        }
                        result = Some(block);
                    }
                }
                _ => {}
            }
        }
        blocks.push(Cell::new(result));
    }
    let arena = blocks.as_slice();
    for (i, entry) in arena.iter().enumerate().skip(1).rev() {
        if let Some(mut block) = entry.get() {
            block.stack(arena, tree, i == root, &mut lines)?;
            entry.set(Some(block));
        }
    }
    let mut output = Layout {
        boxes: Buf::new(), colors: Buf::new(), borders: Buf::new(), glyphs: Buf::new(), canvas,
    };
    for (i, entry) in arena.iter().enumerate() {
        if let Some(mut block) = entry.get() {
            let offset = if i == root {
                block.before.size()
            } else {
                let parent = tree.node(i)?.parent().ok_or(Limit)?;
                arena.get(parent).ok_or(Limit)?.get().ok_or(Limit)?.rect.y
            };
            block.rect.y = bounded(block.rect.y + offset)?;
            // Overflow to the left or above the viewport is clipped in LTR flow.
            // A scrollbar on the opposite edge would change the containing block.
            if block.rect.x + block.rect.width > f64::from(width)
                || block.rect.y + block.rect.height > f64::from(height) {
                return Err(Unsupported("viewport scrollbars"));
            }
            entry.set(Some(block));
            if let Some(index) = block.paragraph {
                let paragraph = lines.paragraphs.as_slice().get(index).ok_or(Limit)?;
                paragraph.place(&block, (width, height), &mut output.glyphs)?;
            }
            output.boxes.push(block.rect);
            output.colors.push(block.background);
            output.borders.push(block.borders);
        }
    }
    Ok(output)
}

#[test]
fn visible_elements_need_their_own_formatting_even_when_empty() {
    for tag in ["span", "a", "em", "data", "br", "wbr", "custom-box", "ul", "ol", "li", "menu",
        "dt", "dd", "dl", "pre", "h1", "h2", "h3", "h4", "h5", "h6", "hr", "figure", "blockquote"] {
        assert!(matches!(check_block(tag), Err(Unsupported(_))), "{tag}");
    }
    for tag in ["html", "body", "p", "section", "div", "article", "main", "aside"] {
        assert_eq!(check_block(tag), Ok(()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bordered() -> Style {
        Style {
            visible: true,
            width: Length::Px(24.),
            height: Length::Px(20.),
            margin: [Length::Px(0.); 4],
            padding: [Length::Px(2.); 4],
            border: [1., 2., 3., 4.].map(|width| Border { width, color: Color::default() }),
            color: Color([0, 0, 0, 255]),
            background: Color::default(),
            border_box: true,
        }
    }

    #[test]
    fn transparent_borders_reduce_the_containing_block_and_separate_margins() -> Result<()> {
        let block = Block::new(1, bordered(), 0., 100., None)?;
        assert_eq!(block.rect.width, 24.);
        assert_eq!(block.content_x, 6.);
        assert_eq!(block.content_width, 14.);
        assert_eq!(block.definite_height, Some(12.));
        assert_eq!((block.top, block.bottom), (3., 5.));

        let mut style = bordered();
        style.border_box = false;
        style.padding = [Length::Px(0.); 4];
        let content = Block::new(1, style, 0., 100., None)?;
        assert_eq!(content.rect.width, 30.);
        assert_eq!(content.content_width, 24.);
        assert_eq!(content.definite_height, Some(20.));
        assert_eq!((content.top, content.bottom), (1., 3.));
        Ok(())
    }

    #[test]
    fn auto_margins_and_undersized_border_boxes_preserve_the_edges() -> Result<()> {
        let mut style = bordered();
        style.margin = [Length::Auto; 4];
        style.width = Length::Px(1.);
        style.height = Length::Percent(1.);
        let block = Block::new(1, style, 0., 100., Some(100.))?;
        assert_eq!(block.rect.x, 45.);
        assert_eq!(block.rect.width, 10.);
        assert_eq!(block.content_width, 0.);
        assert_eq!(block.definite_height, Some(0.));
        style.width = Length::Auto;
        let block = Block::new(1, style, 0., 100., None)?;
        assert_eq!(block.rect.width, 100.);
        assert_eq!(block.content_width, 90.);
        assert_eq!(block.definite_height, None);
        Ok(())
    }
}
