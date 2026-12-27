//! Normal flow for horizontal, left-to-right blocks and plain inline content.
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
use web_css::{BackgroundClip, Border, Color, Display, Length, MarginTrim, Style, Styles, Viewport};
use web_dom::Error::{Limit, Unsupported};
use web_dom::{Buf, Data, Element, Result, Tree};

mod lines;
use lines::{Content, Lines};
#[doc(inline)]
pub use lines::{Font, Glyph, Metrics, PositionedGlyph};

/// Thickness of a classic desktop scrollbar at scale one, in CSS pixels.
pub const SCROLLBAR_WIDTH: u32 = 15;

/// Client and scrollable document dimensions, in whole CSS pixels.
/// A scrollbar can remain after reflow removes the overflow that caused it.
/// Compare the client dimensions with the outer viewport to locate the bars.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Extent {
    /// Width available to the document, possibly zero on tiny viewports.
    pub client_width: u32,
    /// Height available to the document, possibly zero on tiny viewports.
    pub client_height: u32,
    /// Content width, at least the client width.
    pub content_width: u32,
    /// Content height, at least the client height.
    pub content_height: u32,
}

impl Extent {
    fn new(client: Viewport) -> Self {
        Self {
            client_width: client.width, client_height: client.height,
            content_width: client.width, content_height: client.height,
        }
    }

    fn include(&mut self, rect: Rect) -> Result<()> {
        // Empty border boxes do not propagate overflow. Their flow height
        // and collapsed margins can still enlarge a nonempty ancestor.
        if rect.width <= 0. || rect.height <= 0. { return Ok(()); }
        let bottom = bounded(rect.y + rect.height)?;
        if bottom <= 0. { return Ok(()); }
        let right = bounded(rect.x + rect.width)?;
        self.content_width = self.content_width.max(right.round() as u32);
        self.content_height = self.content_height.max(bottom.round() as u32);
        Ok(())
    }

    fn next_client(self, outer: Viewport) -> Viewport {
        // Reserve bars monotonically. A reduced line width can introduce
        // overflow on the other axis, even if the first axis now fits.
        let mut vertical = self.client_width < outer.width || self.content_height > self.client_height;
        let mut horizontal = self.client_height < outer.height || self.content_width > self.client_width;
        horizontal |= vertical && outer.width < SCROLLBAR_WIDTH;
        vertical |= horizontal && outer.height < SCROLLBAR_WIDTH;
        Viewport {
            width: if vertical { outer.width.saturating_sub(SCROLLBAR_WIDTH) } else { outer.width },
            height: if horizontal { outer.height.saturating_sub(SCROLLBAR_WIDTH) } else { outer.height },
        }
    }
}

/// One border box in document CSS pixels, before applying any scroll offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutBox {
    pub node: u64,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl LayoutBox {
    fn translated(self, x: f64, y: f64) -> Result<Self> {
        Ok(Self { x: bounded(x + self.x)?, y: bounded(y + self.y)?, ..self })
    }

    fn enclosing(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Self {
            node: self.node, x, y,
            width: (self.x + self.width).max(other.x + other.width) - x,
            height: (self.y + self.height).max(other.y + other.height) - y,
        }
    }

    /// Test a one-pixel mouse probe against this rectangle.
    /// Viewport coordinates snap to the nearest 1/64 CSS pixel.
    pub fn intersects_pixel(&self, x: f64, y: f64) -> bool {
        let x = (x * 64.).round() / 64.;
        let y = (y * 64.).round() / 64.;
        self.width > 0. && self.height > 0.
            && x < self.x + self.width && x + 1. > self.x
            && y < self.y + self.height && y + 1. > self.y
    }
}

/// An axis-aligned rectangle in document CSS pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    fn inset(self, [top, right, bottom, left]: [f64; 4]) -> Self {
        Self {
            x: self.x + left,
            y: self.y + top,
            width: (self.width - left - right).max(0.),
            height: (self.height - top - bottom).max(0.),
        }
    }
}

/// The four used CSS boxes for one document node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxModel {
    pub node: u64,
    pub content: Rect,
    pub padding: Rect,
    pub border: Rect,
    pub margin: Rect,
}

#[derive(Debug)]
struct Edges {
    content: Rect,
    margin: [f64; 4],
}

/// The geometry and backgrounds of one update, in document order.
#[derive(Debug)]
pub struct Layout {
    boxes: Buf<LayoutBox>,
    fragments: Buf<LayoutBox>,
    text_hits: Buf<LayoutBox>,
    // Preorder makes a subtree a contiguous slice. Each inspector leaf
    // consumes a node or a shaped advance, independent of ancestor depth.
    quads: Buf<LayoutBox>,
    carets: Buf<LayoutBox>,
    inline_ends: Buf<(u64, u64)>,
    edges: Buf<Edges>,
    colors: Buf<Color>,
    background_insets: Buf<[f64; 4]>,
    borders: Buf<[Border; 4]>,
    glyphs: Buf<PositionedGlyph>,
    canvas: Color,
    extent: Extent,
}

impl Layout {
    fn new(canvas: Color) -> Self {
        Self {
            boxes: Buf::new(), fragments: Buf::new(), text_hits: Buf::new(), edges: Buf::new(),
            quads: Buf::new(), carets: Buf::new(), inline_ends: Buf::new(),
            colors: Buf::new(), background_insets: Buf::new(),
            borders: Buf::new(), glyphs: Buf::new(), canvas, extent: Extent::default(),
        }
    }

    fn push(&mut self, block: &Block) {
        self.boxes.push(block.rect);
        self.fragments.push(block.rect);
        self.quads.push(block.rect);
        self.edges.push(Edges {
            content: Rect {
                x: block.content_x,
                y: block.rect.y + block.top,
                width: block.content_width,
                height: block.rect.height - block.top - block.bottom,
            },
            margin: block.margin,
        });
        self.colors.push(block.background);
        self.background_insets.push(block.background_insets);
        self.borders.push(block.borders);
    }

    fn push_inline(&mut self, rect: LayoutBox) {
        let LayoutBox { x, y, width, height, .. } = rect;
        self.boxes.push(rect);
        self.edges.push(Edges { content: Rect { x, y, width, height }, margin: [0.; 4] });
        self.colors.push(Color::default());
        self.background_insets.push([0.; 4]);
        self.borders.push([Border::default(); 4]);
    }

    /// Return the client and content dimensions for this layout.
    pub fn extent(&self) -> Extent { self.extent }

    /// One bounding box per generated element in document order.
    /// This encloses the nonempty [fragments](Self::fragments), or the last empty one.
    pub fn boxes(&self) -> &[LayoutBox] { self.boxes.as_slice() }

    /// Border rectangles in document order, then line order within an element.
    /// For pointer targeting, use [Self::hit_regions] to account for paint order.
    pub fn fragments(&self) -> &[LayoutBox] { self.fragments.as_slice() }

    /// Visit mouse targets in front-to-back order.
    /// Test each with [LayoutBox::intersects_pixel]. Text targets its direct
    /// parent, including when a probe overlaps adjacent runs or lines.
    pub fn hit_regions(&self) -> impl Iterator<Item = &LayoutBox> {
        self.text_hits.as_slice().iter().rev().chain(self.fragments().iter().rev())
    }

    /// Document-space client rectangles for one element, empty if hidden.
    /// Subtract the page offset for viewport coordinates.
    pub fn client_rects(&self, node: u64) -> &[LayoutBox] {
        let rects = self.fragments();
        let start = rects.partition_point(|rect| rect.node < node);
        let end = rects.partition_point(|rect| rect.node <= node);
        &rects[start..end]
    }

    /// Return inspector quads in document CSS pixels and content order.
    ///
    /// Blocks return their border box. Inlines share their descendants'
    /// fragments, one per text node per line, empty inline or forced break.
    /// Each fragment identifies its source node. Hidden nodes and fully
    /// collapsed whitespace contribute no quads.
    pub fn content_quads(&self, node: u64) -> &[LayoutBox] {
        let ends = self.inline_ends.as_slice();
        let end = ends.binary_search_by_key(&node, |&(id, _)| id)
            .map_or(node.saturating_add(1), |i| ends[i].1);
        let quads = self.quads.as_slice();
        let start = quads.partition_point(|rect| rect.node < node);
        let after = quads.partition_point(|rect| rect.node < end);
        &quads[start..after]
    }

    /// Enclose [Self::content_quads] including zero-width line breaks.
    /// A collapsed inline retains its caret rectangle. Nodes without
    /// geometry return `None`.
    pub fn inspector_bounds(&self, node: u64) -> Option<Rect> {
        let carets = self.carets.as_slice();
        let bounds = self.content_quads(node).iter().copied().reduce(LayoutBox::enclosing)
            .or_else(|| carets.binary_search_by_key(&node, |rect| rect.node).ok().map(|i| carets[i]))?;
        let LayoutBox { x, y, width, height, .. } = bounds;
        Some(Rect { x, y, width, height })
    }

    /// Inspect the same generated elements as [`Self::boxes`], in document order.
    /// Each box keeps its own margins across collapse and trimming. An inverted
    /// margin extent has zero size at the adjusted origin.
    ///
    /// ```
    /// # fn inspect(frame: &web_layout::Layout) {
    /// for (model, rect) in frame.models().zip(frame.boxes()) {
    ///     assert_eq!(model.node, rect.node);
    ///     assert_eq!(model.border.width, rect.width);
    /// }
    /// # }
    /// ```
    pub fn models(&self) -> impl Iterator<Item = BoxModel> {
        self.boxes().iter().zip(self.borders()).zip(self.edges.as_slice()).map(|((&rect, borders), edges)| {
            let LayoutBox { node, x, y, width, height } = rect;
            let border = Rect { x, y, width, height };
            BoxModel {
                node,
                content: edges.content,
                padding: border.inset(borders.map(|b| b.device_width(1))),
                border,
                margin: border.inset(edges.margin.map(|n| -n)),
            }
        })
    }

    /// Pair each box with its background after propagation to the canvas.
    pub fn backgrounds(&self) -> impl Iterator<Item = (&LayoutBox, Color)> {
        self.boxes().iter().zip(self.colors.as_slice().iter().copied())
    }

    /// Insets from each border box in CSS pixels, clockwise from the top.
    pub fn background_insets(&self) -> &[[f64; 4]] { self.background_insets.as_slice() }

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
    background_insets: [f64; 4],
    borders: [Border; 4],
    content_x: f64,
    content_width: f64,
    definite_height: Option<f64>,
    height_limits: Limits,
    margin: [f64; 4],
    before: Margin,
    after: Margin,
    trim: MarginTrim,
    last_solid: Option<u64>,
    children_end: f64,
    collapses_bottom: bool,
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

#[derive(Clone, Copy, Debug)]
struct Limits {
    min: f64,
    max: Option<f64>,
}

impl Limits {
    fn constrain(self, size: f64) -> f64 {
        self.max.map_or(size, |max| size.min(max)).max(self.min)
    }
}

impl Block {
    fn new(i: usize, style: Style, x: f64, width: f64, height: Option<f64>) -> Result<Self> {
        let edge = |length: Length| used(length.resolve(Some(width)).unwrap_or(0.));
        let borders = style.border.map(|border| border.device_width(1));
        let [top, right, bottom, left] = std::array::from_fn(|i| edge(style.padding[i]) + borders[i]);
        let background_insets = match style.background_clip {
            BackgroundClip::Border => [0.; 4],
            BackgroundClip::Padding => borders,
            BackgroundClip::Content => [top, right, bottom, left],
        };
        let [before, end, after, start] = style.margin.map(edge);
        let content = |basis, edges| {
            let inset = if style.border_box { edges } else { 0. };
            move |length: Length| length.resolve(basis).map(|n| (used(n) - inset).max(0.))
        };
        let horizontal = content(Some(width), left + right);
        let vertical = content(height, top + bottom);
        let width_limits = Limits {
            min: horizontal(style.min_width).unwrap_or(0.),
            max: style.max_width.and_then(horizontal),
        };
        let height_limits = Limits {
            min: vertical(style.min_height).unwrap_or(0.),
            max: style.max_height.and_then(vertical),
        };
        let available = width - start - end - left - right;
        let inner = width_limits.constrain(horizontal(style.width).unwrap_or(available));
        let extra = (available - inner).max(0.);
        let offset = match (style.margin[3], style.margin[1]) {
            (Length::Auto, Length::Auto) => used(extra / 2.),
            (Length::Auto, _) => extra,
            _ => start,
        };
        let end = if style.margin[1] == Length::Auto { width - inner - left - right - offset } else { end };
        let definite_height = vertical(style.height).map(|h| height_limits.constrain(h));
        let rect = LayoutBox {
            node: i as u64,
            x: bounded(x + offset)?,
            y: 0.,
            width: bounded(inner + left + right)?,
            height: 0.,
        };
        Ok(Self {
            rect, background: style.background, background_insets, borders: style.border,
            content_x: rect.x + left, content_width: inner,
            definite_height, height_limits, before: Margin::new(before), after: Margin::new(after),
            margin: [before, end, after, offset],
            trim: style.margin_trim, last_solid: None, children_end: top, collapses_bottom: false,
            top, bottom, through: false,
            paragraph: None, italic: false,
        })
    }

    fn place_child(&mut self, child: &mut Self, pending: &mut Margin, root: bool) {
        let leading = self.last_solid.is_none();
        let adjoining_top = leading && !root && self.top == 0.;
        let trim_start = leading && self.trim.block_start;
        if !trim_start {
            *pending = pending.join(child.before);
        }
        child.rect.y = self.children_end + if adjoining_top { 0. } else { pending.size() };
        if child.through {
            if !trim_start { *pending = pending.join(child.after); }
        } else {
            if adjoining_top { self.before = self.before.join(*pending); }
            self.last_solid = Some(child.rect.node);
            self.children_end = child.rect.y + child.rect.height;
            *pending = child.after;
        }
    }

    fn apply_parent_trim(&mut self, parent: &Self) {
        if !parent.trim.block_end || parent.last_solid.is_some_and(|last| self.rect.node < last) { return; }
        if self.through { self.rect.y = parent.children_end; }
        if self.collapses_bottom { self.trim.block_end = true; }
    }

    fn position(&mut self, parent: Option<&Self>) -> Result<()> {
        let offset = if let Some(parent) = parent {
            self.apply_parent_trim(parent);
            parent.rect.y
        } else {
            self.before.size()
        };
        self.rect.y = bounded(self.rect.y + offset)?;
        Ok(())
    }

    fn stack(
        &mut self, arena: &[Cell<Option<Self>>], inline: &[Option<Inline>],
        tree: &Tree<'_>, root: bool, lines: &mut Lines<'_>, poll: &mut dyn FnMut() -> Result<()>,
    ) -> Result<()> {
        let i = self.rect.node as usize;
        let mut content = Content::new();
        let mut has_blocks = false;
        let mut pending = Margin::default();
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
                self.place_child(&mut child, &mut pending, root);
                entry.set(Some(child));
            } else {
                for (offset, piece) in inline.get(j..node.end()).ok_or(Limit)?.iter().enumerate() {
                    let Some(piece) = piece else { continue; };
                    let index = j + offset;
                    match piece {
                        Inline::Text(color) => {
                            let node = tree.node(index)?;
                            content.mark_text(index, node.parent().ok_or(Limit)?);
                            let data = node.data();
                            let Data::Text(text) = &*data else { return Err(Limit); };
                            lines.append(&mut content, text, *color)?;
                        }
                        Inline::Span | Inline::Break => {
                            content.mark_element(index, tree.node(index)?.end());
                            if matches!(piece, Inline::Break) { content.line_break()?; }
                        }
                    }
                }
            }
            j = node.end();
        }
        self.paragraph = lines.format(content, self.content_width, poll)?;
        if let Some(index) = self.paragraph {
            if has_blocks { return Err(Unsupported("mixed block and inline layout")); }
            let height = lines.paragraphs.as_slice().get(index).ok_or(Limit)?.height;
            if self.italic && height > 0. { return Err(Unsupported("italic text")); }
            self.children_end += height;
        }
        self.finish_stack(pending, root)
    }

    fn finish_stack(&mut self, mut pending: Margin, root: bool) -> Result<()> {
        let empty = self.last_solid.is_none() && self.children_end == self.top;
        if self.trim.block_end {
            pending = Margin::default();
        } else if empty && !root && self.top == 0. {
            self.before = self.before.join(pending);
            pending = Margin::default();
        }
        let mut cursor = self.children_end;
        let adjoining_bottom = !root && self.bottom == 0. && self.definite_height.is_none();
        if !adjoining_bottom { cursor += pending.size(); }
        let height = self.finish_height(cursor - self.top, adjoining_bottom.then_some(pending));
        self.through = !root && empty && self.top == 0. && self.bottom == 0. && height == 0.;
        if self.through {
            self.after = self.before.join(self.after);
        }
        self.rect.height = bounded(self.top + height + self.bottom)?;
        Ok(())
    }

    fn finish_height(&mut self, natural: f64, adjoining: Option<Margin>) -> f64 {
        if let Some(height) = self.definite_height { return height; }
        let natural = natural.max(0.);
        let height = self.height_limits.constrain(natural);
        if height == natural && let Some(margin) = adjoining {
            self.collapses_bottom = true;
            self.after = self.after.join(margin);
        }
        height
    }
}

#[derive(Clone, Copy)]
enum Inline {
    Span,
    Text(Color),
    Break,
}

// An author display declaration changes the outer box, but it cannot
// erase special formatting, replaced content or element-specific defaults.
fn ordinary_flow(tag: &str) -> bool {
    Display::for_tag(tag) == Display::Inline && !matches!(tag,
        "span" | "data" | "time" | "a" | "br" | "wbr"
        | "abbr" | "acronym" | "b" | "bdi" | "bdo" | "big" | "cite" | "code" | "del"
        | "dfn" | "em" | "font" | "i" | "ins" | "kbd" | "mark" | "nobr" | "q" | "s"
        | "samp" | "small" | "strike" | "strong" | "sub" | "sup" | "tt" | "u" | "var"
        | "ruby" | "rb" | "rp" | "rt" | "rtc"
        | "img" | "picture" | "source" | "canvas" | "iframe" | "object" | "embed" | "audio"
        | "video" | "track" | "map" | "area" | "param" | "svg" | "math"
        | "table" | "caption" | "col" | "colgroup" | "thead" | "tbody" | "tfoot" | "tr" | "th" | "td"
        | "label" | "input" | "button" | "select" | "option" | "optgroup" | "textarea" | "legend"
        | "datalist" | "output" | "progress" | "meter" | "selectedcontent" | "dialog"
        | "base" | "noscript" | "template" | "slot" | "xmp" | "plaintext" | "noembed" | "frameset"
        | "frame" | "noframes" | "marquee" | "applet" | "basefont" | "bgsound" | "keygen"
        | "isindex" | "fencedframe")
}

fn plain_inline(element: &Element, style: Style) -> Result<Inline> {
    if style.background.0[3] != 0 || style.border.iter().any(|b| b.width != 0.)
        || style.margin != [Length::Px(0.); 4] || style.padding != [Length::Px(0.); 4] {
        return Err(Unsupported("inline decoration or spacing"));
    }
    match element.tag.as_str() {
        "br" if element.attr("clear").is_none() => Ok(Inline::Break),
        "span" | "data" | "time" | "div" | "section" => Ok(Inline::Span),
        "a" if element.attr("href").is_none() => Ok(Inline::Span),
        tag if ordinary_flow(tag) => Ok(Inline::Span),
        _ => Err(Unsupported("inline formatting")),
    }
}

fn check_block(tag: &str) -> Result<()> {
    match tag {
        "html" | "body" | "div" | "p" | "section" | "article" | "header" | "footer"
            | "main" | "aside" | "nav" | "address" | "search" | "figcaption" | "hgroup" => Ok(()),
        "ol" | "ul" | "li" | "menu" | "dir" => Err(Unsupported("list layout")),
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "hr" | "blockquote" | "figure"
            | "pre" | "listing" | "dl" | "dt" | "dd" | "center" => Err(Unsupported("element default style")),
        _ if ordinary_flow(tag) => Ok(()),
        _ => Err(Unsupported("inline layout")),
    }
}

/// Rebuild all boxes together. A visible text run requires a line formatter.
///
/// # Errors
/// Rejects unsupported style, text or scrolling and geometry outside the layout budget.
pub fn layout(tree: &Tree<'_>, styles: &mut Styles, width: u32, height: u32) -> Result<Layout> {
    rebuild(tree, styles, Viewport { width, height }, None, Scrolling::Reject, &mut || Ok(()))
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
    rebuild(tree, styles, Viewport { width, height }, Some(font), Scrolling::Reject, &mut || Ok(()))
}

/// Lay out a scale-one desktop document with classic scrollbars.
/// Resolve viewport units against the outer viewport and percentages against
/// the containing block. All geometry stays in document coordinates. A font
/// is required for visible text and must support repeated shaping. The poll
/// callback checks for cancellation and must never run page code.
///
/// ```
/// # fn measure(tree: &web_dom::Tree<'_>) -> web_dom::Result<()> {
/// let mut styles = web_css::Styles::default();
/// let layout = web_layout::scroll_layout(tree, &mut styles, 800, 600, None, || Ok(()))?;
/// let extent = layout.extent();
/// assert!(extent.client_width <= 800);
/// assert!(extent.content_height >= extent.client_height);
/// # Ok(())
/// # }
/// ```
///
/// # Errors
/// Propagates polling failures. Rejects empty or excessive viewports,
/// unsupported layout, invalid font data and work exceeding the shared
/// style, glyph or fragment budgets.
pub fn scroll_layout(
    tree: &Tree<'_>, styles: &mut Styles, width: u32, height: u32, font: Option<&mut dyn Font>,
    mut poll: impl FnMut() -> Result<()>,
) -> Result<Layout> {
    rebuild(tree, styles, Viewport { width, height }, font, Scrolling::Classic, &mut poll)
}

enum Scrolling { Reject, Classic }

fn rebuild(
    tree: &Tree<'_>, styles: &mut Styles, outer: Viewport, font: Option<&mut dyn Font>, scrolling: Scrolling,
    poll: &mut dyn FnMut() -> Result<()>,
) -> Result<Layout> {
    poll()?;
    if outer.width == 0 || outer.height == 0 { return Err(Limit); }
    bounded(f64::from(outer.width))?;
    bounded(f64::from(outer.height))?;
    let mut lines = Lines::new(font);
    let mut computed = Buf::new();
    styles.begin_layout();
    let mut client = outer;
    // Each additional pass must add at least one of the two scrollbars.
    for _ in 0..3 {
        let layout = arrange(tree, styles, outer, client, &mut computed, &mut lines, poll)?;
        poll()?;
        let next = layout.extent.next_client(outer);
        if next == client { return Ok(layout); }
        if matches!(scrolling, Scrolling::Reject) { return Err(Unsupported("viewport scrollbars")); }
        client = next;
        // Discard previous placement but keep cumulative line layout budgets.
        lines.paragraphs = Buf::new();
    }
    Err(Limit)
}

fn arrange(
    tree: &Tree<'_>, styles: &mut Styles, outer: Viewport, client: Viewport,
    computed: &mut Buf<Option<Style>>, lines: &mut Lines<'_>, poll: &mut dyn FnMut() -> Result<()>,
) -> Result<Layout> {
    let mut blocks: Buf<Cell<Option<Block>>> = Buf::new();
    let mut inline: Buf<Option<Inline>> = Buf::new();
    let mut canvas = Color::default();
    let mut root = 0;
    let count = tree.count();
    if tree.current() != 0 || tree.node(0)?.end() != count { return Err(Limit); }
    for i in 0..count {
        poll()?;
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
        let parent_inline = matches!(inline.as_slice().get(parent), Some(Some(Inline::Span)));
        let (inherited, text_color) = if parent_block.is_some() || parent_inline {
            let style = computed.as_slice().get(parent).and_then(Option::as_ref).ok_or(Limit)?;
            (Some(style.foreground), Some(style.color))
        } else {
            (None, None)
        };
        // Only containing blocks change across passes. Keep viewport units,
        // selector matching and inline style charges fixed for the update.
        let style = if let Some(style) = computed.as_slice().get(i) {
            *style
        } else {
            let style = styles.resolve(tree, i, inherited, outer)?;
            computed.push(style);
            style
        };
        let mut result = None;
        let mut piece = None;
        if parent == 0 || inherited.is_some() {
            match &*node.data() {
                Data::Text(text) if parent == 0 && text.split_ascii_whitespace().next().is_some() => {
                    return Err(Unsupported("text layout"));
                }
                Data::Text(_) => piece = text_color.map(Inline::Text),
                Data::Element(element) => {
                    let style = style.ok_or(Limit)?;
                    if style.display == Display::Inline {
                        piece = Some(plain_inline(element, style)?);
                    } else if style.display == Display::Block {
                        let (x, w, h) = if parent == 0 {
                            (0., f64::from(client.width), Some(f64::from(client.height)))
                        } else {
                            let p = parent_block.ok_or(Unsupported("block inside inline"))?;
                            (p.content_x, p.content_width, p.definite_height)
                        };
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
        inline.push(piece);
    }
    let arena = blocks.as_slice();
    for (i, entry) in arena.iter().enumerate().skip(1).rev() {
        poll()?;
        if let Some(mut block) = entry.get() {
            block.stack(arena, inline.as_slice(), tree, i == root, lines, poll)?;
            entry.set(Some(block));
        }
    }
    let mut output = Layout::new(canvas);
    output.extent = Extent::new(client);
    for (i, entry) in arena.iter().enumerate() {
        poll()?;
        if let Some(mut block) = entry.get() {
            if i == root {
                block.position(None)?;
            } else {
                let parent = tree.node(i)?.parent().ok_or(Limit)?;
                let parent = arena.get(parent).ok_or(Limit)?.get().ok_or(Limit)?;
                block.position(Some(&parent))?;
            }
            let LayoutBox { x, y, width, height, .. } = block.rect;
            let border = Rect { x, y, width, height };
            output.extent.include(border)?;
            if i == root {
                // The root's margins participate in the initial containing
                // block. Descendant margins already affect flow placement.
                output.extent.include(border.inset(block.margin.map(|edge| -edge)))?;
            }
            entry.set(Some(block));
            output.push(&block);
            if let Some(index) = block.paragraph {
                let paragraph = lines.paragraphs.as_slice().get(index).ok_or(Limit)?;
                paragraph.place(&block, &mut output)?;
            }
        }
    }
    Ok(output)
}

#[test]
fn visible_elements_need_their_own_formatting_even_when_empty() {
    for tag in ["span", "a", "em", "data", "br", "wbr", "img", "input", "table", "ul", "ol", "li", "menu",
        "dt", "dd", "dl", "pre", "h1", "h2", "h3", "h4", "h5", "h6", "hr", "figure", "blockquote"] {
        assert!(matches!(check_block(tag), Err(Unsupported(_))), "{tag}");
    }
    for tag in ["html", "body", "p", "section", "div", "article", "main", "aside", "custom-box", "unlisted"] {
        assert_eq!(check_block(tag), Ok(()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bordered() -> Style {
        Style {
            display: Display::Block,
            width: Length::Px(24.),
            height: Length::Px(20.),
            min_width: Length::Auto,
            min_height: Length::Auto,
            max_width: None,
            max_height: None,
            margin: [Length::Px(0.); 4],
            margin_trim: MarginTrim::default(),
            padding: [Length::Px(2.); 4],
            border: [1., 2., 3., 4.].map(|width| Border { width, color: Color::default() }),
            foreground: Color([0, 0, 0, 255]).into(),
            color: Color([0, 0, 0, 255]),
            background: Color::default(),
            background_clip: BackgroundClip::default(),
            border_box: true,
        }
    }

    #[test]
    fn background_clip_uses_resolved_edges_without_changing_the_border_box() -> Result<()> {
        let mut style = bordered();
        style.padding = [Length::Percent(2.), Length::Px(3.5), Length::Px(7.), Length::Px(8.25)];
        style.border[0].width = 1.75;
        for (clip, expected) in [
            (BackgroundClip::Border, [0.; 4]),
            (BackgroundClip::Padding, [1., 2., 3., 4.]),
            (BackgroundClip::Content, [3., 5.5, 10., 12.25]),
        ] {
            style.background_clip = clip;
            let mut block = Block::new(1, style, 0., 100., None)?;
            block.finish_stack(Margin::default(), false)?;
            assert_eq!(block.background_insets, expected);
            assert_eq!((block.rect.width, block.rect.height), (24., 20.));
            assert_eq!((block.content_x, block.content_width), (12.25, 6.25));
        }
        Ok(())
    }

    #[test]
    fn trim_discards_leading_empty_margins_but_keeps_the_sibling_gap() -> Result<()> {
        let mut parent = flow(1, Length::Auto, [4., 7.])?;
        parent.trim = MarginTrim { block_start: true, block_end: true };
        let mut children = [
            flow(2, Length::Auto, [10., 50.])?,
            flow(3, Length::Px(5.), [30., 9.])?,
            flow(4, Length::Px(6.), [-3., -40.])?,
        ];
        for child in &mut children { child.finish_stack(Margin::default(), false)?; }
        stack_children(&mut parent, &mut children)?;
        assert_eq!(children.map(|b| b.rect.y), [0., 0., 11.]);
        assert_eq!(parent.rect.height, 17.);
        assert_eq!((parent.before.size(), parent.after.size()), (4., 7.));
        Ok(())
    }

    fn flow(node: usize, height: Length, [before, after]: [f64; 2]) -> Result<Block> {
        let style = Style {
            height,
            border: [Border::default(); 4],
            padding: [Length::Px(0.); 4],
            margin: [before, 0., after, 0.].map(Length::Px),
            ..bordered()
        };
        Block::new(node, style, 0., 100., None)
    }

    #[test]
    fn asymmetric_box_after_collapse_matches_all_four_hydrogen_rectangles() -> Result<()> {
        let body_style = Style {
            width: Length::Auto, height: Length::Auto, margin: [Length::Px(8.); 4],
            padding: [Length::Px(0.); 4], border: [Border::default(); 4], ..bordered()
        };
        let div_style = Style {
            width: Length::Px(100.), height: Length::Px(21.5), border_box: false,
            margin: [11., -12., 1., 3.5].map(Length::Px),
            padding: [8., 2., 3.5, 7.].map(Length::Px),
            border: [Border { width: 2., color: Color::default() }; 4], ..body_style
        };
        for width in [800., 320.] {
            let root_style = Style { margin: [Length::Px(0.); 4], ..body_style };
            let mut root = Block::new(2, root_style, 0., width, Some(600.))?;
            let mut body = Block::new(4, body_style, 0., width, None)?;
            let mut div = Block::new(5, div_style, body.content_x, body.content_width, None)?;
            div.finish_stack(Margin::default(), false)?;
            stack_children(&mut body, std::slice::from_mut(&mut div))?;
            let mut pending = Margin::default();
            root.place_child(&mut body, &mut pending, true);
            root.finish_stack(pending, true)?;
            root.position(None)?;
            body.position(Some(&root))?;
            div.position(Some(&body))?;
            let mut layout = Layout::new(Color::default());
            layout.push(&root);
            layout.push(&body);
            layout.push(&div);
            let mut models = layout.models();
            let root = models.next().ok_or(Limit)?;
            assert_eq!(root.node, 2);
            assert_eq!(root.border, Rect { x: 0., y: 0., width, height: 56. });
            let first = models.next().ok_or(Limit)?;
            assert_eq!(first.node, 4);
            assert_eq!(first.border, Rect { x: 8., y: 11., width: width - 16., height: 37. });
            assert_eq!(first.margin, Rect { x: 0., y: 3., width, height: 53. });
            assert_eq!(models.next(), Some(BoxModel {
                node: 5,
                content: Rect { x: 20.5, y: 21., width: 100., height: 21.5 },
                padding: Rect { x: 13.5, y: 13., width: 109., height: 33. },
                border: Rect { x: 11.5, y: 11., width: 113., height: 37. },
                margin: Rect { x: 8., y: 0., width: 104.5, height: 49. },
            }));
            assert_eq!(models.next(), None);
        }
        Ok(())
    }

    #[test]
    fn auto_margins_keep_the_fractional_remainder_and_end_overflow() -> Result<()> {
        for (width, start, end, left, extent) in [
            (20.015625, Length::Auto, Length::Auto, 39.984375, 100.),
            (120., Length::Auto, Length::Auto, 0., 100.),
            (120., Length::Px(10.), Length::Auto, 10., 100.),
            (120., Length::Auto, Length::Px(5.), 0., 125.),
            (160., Length::Auto, Length::Px(-50.), 0., 110.),
            (20., Length::Px(-10.), Length::Px(-35.), -10., 0.),
        ] {
            let style = Style {
                width: Length::Px(width),
                margin: [Length::Auto, end, Length::Auto, start],
                ..bordered()
            };
            let mut block = Block::new(5, style, 34., 100., None)?;
            block.finish_stack(Margin::default(), false)?;
            let mut layout = Layout::new(Color::default());
            layout.push(&block);
            let model = layout.models().next().ok_or(Limit)?;
            assert_eq!(model.border, Rect { x: 34. + left, y: 0., width, height: 20. });
            assert_eq!(model.margin, Rect { x: 34., y: 0., width: extent, height: 20. });
        }
        Ok(())
    }

    #[test]
    fn trimmed_children_still_report_their_own_margins() -> Result<()> {
        let mut parent = flow(1, Length::Auto, [0., 0.])?;
        parent.trim = MarginTrim { block_start: true, block_end: true };
        let mut child = flow(2, Length::Px(10.), [10., 8.])?;
        child.finish_stack(Margin::default(), false)?;
        stack_children(&mut parent, std::slice::from_mut(&mut child))?;
        let mut layout = Layout::new(Color::default());
        layout.push(&child);
        let model = layout.models().next().ok_or(Limit)?;
        assert_eq!(model.border.y, 0.);
        assert_eq!(model.margin, Rect { x: 0., y: -10., width: 24., height: 28. });
        Ok(())
    }

    #[test]
    fn negative_margins_clamp_inverted_extents_at_the_adjusted_origin() -> Result<()> {
        let style = Style { margin: [-20., -12., -10., -22.].map(Length::Px), ..bordered() };
        let mut block = Block::new(7, style, 0., 100., None)?;
        block.finish_stack(Margin::default(), false)?;
        block.position(None)?;
        let mut layout = Layout::new(Color::default());
        layout.push(&block);
        let model = layout.models().next().ok_or(Limit)?;
        assert_eq!(model.margin, Rect { x: 0., y: 0., width: 0., height: 0. });
        assert_eq!(model.padding, Rect { x: -18., y: -19., width: 18., height: 16. });
        assert_eq!(model.content, Rect { x: -16., y: -17., width: 14., height: 12. });
        Ok(())
    }

    fn stack_children(parent: &mut Block, children: &mut [Block]) -> Result<()> {
        let mut pending = Margin::default();
        for child in &mut *children { parent.place_child(child, &mut pending, false); }
        parent.finish_stack(pending, false)?;
        for child in children { child.apply_parent_trim(parent); }
        Ok(())
    }

    #[test]
    fn empty_middle_child_uses_its_start_margin_before_collapsing_its_end() -> Result<()> {
        let mut parent = flow(1, Length::Auto, [0., 0.])?;
        parent.trim = MarginTrim { block_start: true, block_end: true };
        let mut children = [
            flow(2, Length::Px(10.), [0., 3.])?,
            flow(3, Length::Auto, [10., 25.])?,
            flow(4, Length::Px(5.), [0., 0.])?,
        ];
        for child in &mut children { child.finish_stack(Margin::default(), false)?; }
        stack_children(&mut parent, &mut children)?;
        assert_eq!(children.map(|b| b.rect.y), [0., 20., 35.]);
        Ok(())
    }

    #[test]
    fn end_trim_of_an_empty_subtree_does_not_discard_the_containers_margin() -> Result<()> {
        let mut parent = flow(1, Length::Auto, [10., 4.])?;
        parent.trim.block_end = true;
        let mut children = [flow(2, Length::Auto, [40., -8.])?, flow(3, Length::Auto, [-12., 50.])?];
        for child in &mut children { child.finish_stack(Margin::default(), false)?; }
        stack_children(&mut parent, &mut children)?;
        assert!(parent.through);
        assert_eq!((parent.before.size(), parent.after.size()), (10., 10.));
        assert_eq!(children.map(|b| b.rect.y), [0., 0.]);
        Ok(())
    }

    #[test]
    fn end_trim_repositions_nested_empty_children_only_across_adjoining_edges() -> Result<()> {
        for (bottom, expected_height, expected_y) in [(0., 10., 10.), (1., 51., 50.)] {
            let mut outer = flow(1, Length::Auto, [0., 0.])?;
            outer.trim.block_end = true;
            let mut wrapper = flow(2, Length::Auto, [0., 20.])?;
            wrapper.bottom = bottom;
            let mut nested = [flow(3, Length::Px(10.), [0., 30.])?, flow(4, Length::Auto, [40., 0.])?];
            for child in &mut nested { child.finish_stack(Margin::default(), false)?; }
            stack_children(&mut wrapper, &mut nested)?;
            stack_children(&mut outer, std::slice::from_mut(&mut wrapper))?;
            nested[1].apply_parent_trim(&wrapper);
            assert_eq!(nested[1].rect.y, expected_y);
            assert_eq!(outer.rect.height, expected_height);
            assert_eq!(outer.after.size(), 0.);
        }
        Ok(())
    }

    #[test]
    fn auto_width_redistributes_space_after_maximum_and_minimum() -> Result<()> {
        let mut style = bordered();
        style.margin = [Length::Auto; 4];
        style.width = Length::Auto;
        style.max_width = Some(Length::Percent(50.));
        let block = Block::new(1, style, 8., 100., None)?;
        assert_eq!((block.rect.x, block.rect.width, block.content_width), (33., 50., 40.));

        style.width = Length::Px(20.);
        style.min_width = Length::Px(80.);
        style.margin[1] = Length::Px(5.);
        let block = Block::new(1, style, 8., 100., None)?;
        assert_eq!((block.rect.x, block.rect.width, block.content_width), (23., 80., 70.));
        style.border_box = false;
        let block = Block::new(1, style, 8., 100., None)?;
        assert_eq!((block.rect.x, block.rect.width, block.content_width), (13., 90., 80.));

        style.min_width = Length::Px(110.);
        let block = Block::new(1, style, 8., 100., None)?;
        assert_eq!((block.rect.x, block.rect.width), (8., 120.));
        Ok(())
    }

    #[test]
    fn percentages_use_the_constrained_definite_content_height_only() -> Result<()> {
        let mut style = bordered();
        style.height = Length::Percent(80.);
        style.max_height = Some(Length::Calc { px: -2., percent: 50., nonnegative: true });
        let parent = Block::new(1, style, 0., 100., Some(100.))?;
        assert_eq!(parent.definite_height, Some(40.));
        style.height = Length::Auto;
        style.min_height = Length::Percent(50.);
        style.max_height = Some(Length::Px(1.));
        let mut child = Block::new(2, style, 0., parent.content_width, parent.definite_height)?;
        assert_eq!(child.definite_height, None);
        assert_eq!(child.finish_height(10., None), 12.);
        style.max_height = Some(Length::Percent(60.));
        let mut grandchild = Block::new(3, style, 0., child.content_width, child.definite_height)?;
        assert_eq!(grandchild.finish_height(50., None), 50.);
        assert_eq!(grandchild.finish_height(0., None), 0.);
        Ok(())
    }

    #[test]
    fn a_height_constraint_can_separate_the_last_child_margin() -> Result<()> {
        let mut style = bordered();
        style.height = Length::Auto;
        style.border = [Border::default(); 4];
        style.padding = [Length::Px(0.); 4];
        style.min_height = Length::Px(20.);
        style.max_height = Some(Length::Px(30.));
        for (natural, height, after) in [
            (1., 20., 0.), (20., 20., 12.), (25., 25., 12.), (30., 30., 12.), (50., 30., 0.),
        ] {
            let mut block = Block::new(1, style, 0., 100., None)?;
            assert_eq!(block.finish_height(natural, Some(Margin::new(12.))), height);
            assert_eq!(block.after.size(), after);
        }
        Ok(())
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
