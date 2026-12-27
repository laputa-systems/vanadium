//! One scale-one viewport over retained document coordinates.

use super::{Error, Font, Loaded, Masks, Page, Viewport, scripts};
use js_engine::{Buf, Context};
use std::cell::Cell;
use std::num::NonZeroU32;
use web_dom::Data;
use web_layout::Layout;
use web_paint::Offset;
use crate::window::scroll::Position;
use web_protocol::{BoxModel, MAX_PIXELS, MAX_RECTS, MAX_SCROLL_EXTENT, Rect, ViewportMetrics};

#[derive(Default)]
pub(super) struct Scroll {
    dirty: Cell<bool>,
    frame: Option<Frame>,
}

impl Scroll {
    // Script can mutate the DOM through shared references, even if it throws.
    pub(super) fn invalidate(&self) { self.dirty.set(true); }

    pub(super) fn apply_wheel(&mut self, target: [f64; 2]) -> (u32, u32) {
        let frame = self.frame.as_mut().expect("wheel targeting established the viewport");
        let m = frame.place(target);
        (m.x, m.y)
    }

    pub(super) fn reset(&mut self) {
        if let Some(frame) = self.frame.take() { frame.position.set(Offset::default()); }
        self.dirty.set(false);
    }
}

pub(super) struct Frame {
    view: Viewport,
    with_font: bool,
    layout: Layout,
    position: Position,
    remainder: [f64; 2],
}

impl Frame {
    pub(super) fn paint(&self, cx: &Context, masks: Option<&mut dyn Masks>) -> Result<Buf<u8>, Error> {
        let offset = self.position.get();
        let pixels = web_paint::paint_scrolled(&self.layout, self.view.width, self.view.height, offset,
            masks, || cx.poll().map_err(|_| web_dom::Error::Limit));
        scripts::poll(cx)?;
        Ok(pixels?)
    }

    pub(super) fn metrics(&self) -> ViewportMetrics {
        let extent = self.layout.extent();
        let Offset { x, y } = self.position.get();
        ViewportMetrics {
            client_width: extent.client_width, client_height: extent.client_height,
            content_width: extent.content_width, content_height: extent.content_height,
            x, y,
        }
    }

    fn clamp(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let e = self.layout.extent();
        [x.clamp(0., f64::from(e.content_width - e.client_width)),
            y.clamp(0., f64::from(e.content_height - e.client_height))]
    }

    fn exact_position(&self) -> [f64; 2] {
        let offset = self.position.get();
        [f64::from(offset.x) + self.remainder[0], f64::from(offset.y) + self.remainder[1]]
    }

    pub(super) fn wheel_target(&self, dx: f64, dy: f64) -> [f64; 2] {
        let [x, y] = self.exact_position();
        self.clamp([x + dx, y + dy])
    }

    fn place(&mut self, target: [f64; 2]) -> ViewportMetrics {
        // Accumulate fractional wheel motion, but publish only whole CSS pixels.
        let [x, y] = self.clamp(target);
        self.remainder = [x - x.round(), y - y.round()];
        self.position.set(Offset { x: x.round() as u32, y: y.round() as u32 });
        self.metrics()
    }

    fn move_to(&mut self, x: u32, y: u32) -> ViewportMetrics {
        self.place([f64::from(x), f64::from(y)])
    }

    fn rect(&self, x: f64, y: f64, width: f64, height: f64) -> Rect {
        let offset = self.position.get();
        Rect { x: x - f64::from(offset.x), y: y - f64::from(offset.y), width, height }
    }
}

// Center disjoint intervals. For overlapping intervals, the nearest offset
// that contains the shorter interval in the longer one minimizes movement.
fn reveal_axis(offset: u32, client: u32, start: f64, length: f64) -> u32 {
    let current = f64::from(offset);
    let span = f64::from(client);
    let end = start + length.max(1.);
    let last = end - span;
    let target = if start >= current + span || end <= current {
        (start + last) / 2.
    } else {
        current.clamp(start.min(last), start.max(last))
    };
    target.round() as u32
}

fn validate_size(width: u32, height: u32) -> Result<(), Error> {
    let area = u64::from(width) * u64::from(height);
    if area == 0 || area > MAX_PIXELS as u64 { return Err(Error::Limit); }
    Ok(())
}

fn validate_view(view: Viewport) -> Result<(), Error> {
    validate_size(view.width, view.height)?;
    if view.scale == 0 { return Err(Error::Limit); }
    if view.scale != 1 { return Err(Error::Unsupported("scaled scrolling")); }
    Ok(())
}

impl Loaded<'_> {
    fn scroll_layout(&mut self, cx: &Context, view: Viewport, font: Option<&mut dyn Font>) -> Result<Layout, Error> {
        let layout = web_layout::scroll_layout(&self.tree, &mut self.styles,
            view.width, view.height, font, || cx.poll().map_err(|_| web_dom::Error::Limit));
        scripts::poll(cx)?;
        Ok(layout?)
    }
}

impl Page<'_> {
    pub(super) fn frame(&mut self, view: Viewport, font: Option<&mut dyn Font>) -> Result<&mut Frame, Error> {
        let cx = self.cx;
        scripts::poll(cx)?;
        validate_view(view)?;
        let with_font = font.is_some();
        let cache = &mut self.scroll;
        if cache.dirty.get() || cache.frame.as_ref().is_none_or(|f| f.view != view || f.with_font != with_font) {
            let layout = self.loaded.scroll_layout(cx, view, font)?;
            let remainder = cache.frame.as_ref().map_or([0.; 2], |old| old.remainder);
            let mut frame = Frame { view, with_font, layout, position: self.scripts.position(), remainder };
            frame.place(frame.exact_position());
            cache.frame = Some(frame);
            cache.dirty.set(false);
        }
        cache.frame.as_mut().ok_or(Error::Limit)
    }

    /// Return scale-one CSS pixel dimensions and the clamped document offset.
    /// Layout is reused between calls until a resize or script entry. Supply
    /// the same face throughout this page's lifetime, even across adapters.
    /// Font callbacks must not run page code. Window scroll getters return the
    /// last committed offset after script invalidation until a successful layout
    /// clamps it to the new extent. Reading a getter cannot invoke the host font.
    ///
    /// ```
    /// # fn inspect(page: &mut web_page::Page<'_>, face: &mut impl web_page::text::Font)
    /// #     -> Result<(), web_page::Error> {
    /// let view = web_page::Viewport { width: 800, height: 600, scale: 1 };
    /// let metrics = page.viewport(view, face)?;
    /// let end = page.scroll(view, face, 0, metrics.content_height)?;
    /// assert_eq!(end.y, metrics.content_height - metrics.client_height);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// Reports invalid viewport dimensions, unsupported scales, interruption
    /// and failures during layout or shaping.
    pub fn viewport(&mut self, view: Viewport, font: &mut impl Font) -> Result<ViewportMetrics, Error> {
        Ok(self.frame(view, Some(font))?.metrics())
    }

    /// Capture the whole document as scale-one RGBA pixels without scrollbars.
    ///
    /// Pass the same viewport, font and content dimensions as [`Self::viewport`].
    /// The image starts at the document origin. Neither capture nor a failed
    /// attempt resizes the page or changes its scroll offset.
    ///
    /// ```
    /// # use web_page::text::{Font, Masks};
    /// # fn draw(page: &mut web_page::Page<'_>, font: &mut (impl Font + Masks)) -> Result<(), web_page::Error> {
    /// let view = web_page::Viewport { width: 800, height: 600, scale: 1 };
    /// let size = page.viewport(view, font)?;
    /// let pixels = page.capture_with_text(view, font, size.content_width, size.content_height)?;
    /// assert_eq!(pixels.as_slice().len(), (size.content_width * size.content_height * 4) as usize);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// Both surfaces must have 1 through [`MAX_PIXELS`] pixels. Rejects a
    /// mismatched viewport or stale content size. Reports interruption, invalid
    /// scale, and layout, font or painting errors as for [`Self::render_with_text`].
    pub fn capture_with_text(&mut self, view: Viewport, font: &mut (impl Font + Masks),
        content_width: u32, content_height: u32) -> Result<Buf<u8>, Error> {
        let cx = self.cx;
        scripts::poll(cx)?;
        validate_view(view)?;
        validate_size(content_width, content_height)?;
        let fresh;
        let layout = match &self.scroll.frame {
            Some(frame) if frame.view != view => return Err(Error::Failed("capture viewport changed")),
            Some(frame) if frame.with_font && !self.scroll.dirty.get() => &frame.layout,
            _ => {
                fresh = self.loaded.scroll_layout(cx, view, Some(font))?;
                &fresh
            }
        };
        let size = layout.extent();
        if (size.content_width, size.content_height) != (content_width, content_height) {
            return Err(Error::Failed("capture content size changed"));
        }
        let pixels = web_paint::paint_content(layout, Some(font), || cx.poll().map_err(|_| web_dom::Error::Limit));
        scripts::poll(cx)?;
        Ok(pixels?)
    }

    /// Move to absolute CSS pixel coordinates, clamped to the scroll range.
    ///
    /// # Errors
    /// As for [Self::viewport]. Rejects coordinates beyond [MAX_SCROLL_EXTENT].
    pub fn scroll(&mut self, view: Viewport, font: &mut impl Font, x: u32, y: u32)
        -> Result<ViewportMetrics, Error> {
        if x > MAX_SCROLL_EXTENT || y > MAX_SCROLL_EXTENT { return Err(Error::Limit); }
        Ok(self.frame(view, Some(font))?.move_to(x, y))
    }

    /// Bring an element's border box into view if needed, independently on each axis.
    ///
    /// # Errors
    /// As for [Self::viewport]. Fails if the node has no layout box.
    pub fn reveal(&mut self, view: Viewport, font: &mut impl Font, node: u32)
        -> Result<ViewportMetrics, Error> {
        let frame = self.frame(view, Some(font))?;
        let boxes = frame.layout.boxes();
        let i = boxes.binary_search_by_key(&u64::from(node), |b| b.node)
            .map_err(|_| Error::Failed("node has no layout box"))?;
        let b = &boxes[i];
        let m = frame.metrics();
        let x = reveal_axis(m.x, m.client_width, b.x, b.width);
        let y = reveal_axis(m.y, m.client_height, b.y, b.height);
        Ok(frame.move_to(x, y))
    }

    /// Return the frontmost element at a viewport pixel, excluding scrollbar tracks.
    ///
    /// # Errors
    /// As for [Self::viewport]. Coordinates must be finite.
    pub fn hit_test(&mut self, view: Viewport, font: &mut impl Font, x: f64, y: f64)
        -> Result<Option<NonZeroU32>, Error> {
        if !x.is_finite() || !y.is_finite() { return Err(Error::Limit); }
        let cx = self.cx;
        let frame = self.frame(view, Some(font))?;
        let m = frame.metrics();
        if (0.0..f64::from(m.client_width)).contains(&x) && (0.0..f64::from(m.client_height)).contains(&y) {
            for rect in frame.layout.hit_regions() {
                scripts::poll(cx)?;
                if rect.intersects_pixel(x + f64::from(m.x), y + f64::from(m.y)) {
                    let node = u32::try_from(rect.node).map_err(|_| Error::Limit)?;
                    return Ok(Some(NonZeroU32::new(node).ok_or(Error::Limit)?));
                }
            }
        }
        Ok(None)
    }

    /// Copy element box models in document order relative to the viewport.
    ///
    /// # Errors
    /// As for [Self::viewport], including cancellation while copying.
    pub fn boxes(&mut self, view: Viewport, font: &mut impl Font) -> Result<Buf<BoxModel>, Error> {
        let cx = self.cx;
        let frame = self.frame(view, Some(font))?;
        let mut boxes = Buf::new();
        for model in frame.layout.models() {
            scripts::poll(cx)?;
            let [content, padding, border, margin] = [model.content, model.padding, model.border, model.margin]
                .map(|r| frame.rect(r.x, r.y, r.width, r.height));
            let node = u32::try_from(model.node).map_err(|_| Error::Limit)?;
            boxes.push(BoxModel { node, content, padding, border, margin });
        }
        Ok(boxes)
    }

    /// Copy viewport-relative border rectangles, empty for nodes without boxes.
    ///
    /// # Errors
    /// As for [Self::viewport], including cancellation while copying.
    pub fn client_rects(&mut self, view: Viewport, font: &mut impl Font, node: u32)
        -> Result<Buf<Rect>, Error> {
        let cx = self.cx;
        let frame = self.frame(view, Some(font))?;
        let mut rects = Buf::new();
        for r in frame.layout.client_rects(u64::from(node)) {
            scripts::poll(cx)?;
            rects.push(frame.rect(r.x, r.y, r.width, r.height));
        }
        Ok(rects)
    }

    fn inspector_frame(&mut self, view: Viewport, font: &mut impl Font, node: u32) -> Result<&Frame, Error> {
        scripts::poll(self.cx)?;
        let tree = &self.loaded.tree;
        let number = node as usize;
        if number >= tree.count() { return Err(Error::Failed("invalid node number")); }
        if !matches!(&*tree.node(number)?.data(), Data::Element(_) | Data::Text(_)) {
            return Err(Error::Failed("expected an element or text node"));
        }
        Ok(self.frame(view, Some(font))?)
    }

    /// Copy viewport-relative inspector fragments for an element or text node in source order.
    ///
    /// The node number is its current document preorder index. Hidden nodes
    /// return an empty list. Inline runs can include zero-width fragments.
    ///
    /// # Errors
    /// As for [Self::viewport]. Also rejects invalid nodes, cancellation
    /// while copying and lists exceeding [MAX_RECTS].
    pub fn content_quads(&mut self, view: Viewport, font: &mut impl Font, node: u32)
        -> Result<Buf<Rect>, Error> {
        let cx = self.cx;
        let frame = self.inspector_frame(view, font, node)?;
        let runs = frame.layout.content_quads(u64::from(node));
        if runs.len() > MAX_RECTS { return Err(Error::Limit); }
        let mut rects = Buf::new();
        for r in runs {
            scripts::poll(cx)?;
            rects.push(frame.rect(r.x, r.y, r.width, r.height));
        }
        Ok(rects)
    }

    /// Return viewport-relative inspector bounds for an element or text node by current preorder index.
    ///
    /// Hidden nodes return None. A collapsed inline can have caret bounds
    /// even when [Self::content_quads] returns no fragments.
    ///
    /// # Errors
    /// As for [Self::viewport]. Also rejects invalid nodes and cancellation
    /// during the bounds calculation.
    pub fn inspector_bounds(&mut self, view: Viewport, font: &mut impl Font, node: u32)
        -> Result<Option<Rect>, Error> {
        let cx = self.cx;
        let frame = self.inspector_frame(view, font, node)?;
        let bounds = frame.layout.inspector_bounds(u64::from(node));
        scripts::poll(cx)?;
        Ok(bounds.map(|r| frame.rect(r.x, r.y, r.width, r.height)))
    }
}
