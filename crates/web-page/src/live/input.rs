//! Mouse and wheel targeting for normal-flow layout in one window.

use super::{Error, Font, Page, Viewport};
use crate::scripts;
use std::num::NonZeroU32;
use web_api_dom::{MouseInput as MouseEvent, MouseKind};
use web_dom::Data;
use web_protocol::{MouseAction, MouseInput, WheelInput};

impl Page<'_> {
    /// Deliver primary mouse input at a CSS pixel position in this window.
    /// Use the same face as [Self::viewport]. The font must not run page code.
    /// Each event runs its own job checkpoint. Delivery grants no browser permissions.
    ///
    /// A nonzero press count produces a click at the deepest common ancestor
    /// of the press and release targets. Moving the pressed element or an
    /// ancestor before mouseup listeners finish suppresses the click.
    /// A count of two also produces dblclick when the click is delivered.
    ///
    /// # Errors
    /// Fails before dispatch for invalid viewports, scrollbar input,
    /// unsupported hit geometry, and layout or font errors. Execution stops can interrupt a sequence
    /// after earlier listeners have run. An error clears any pending press.
    pub fn mouse(&mut self, viewport: Viewport, font: &mut impl Font, input: MouseInput) -> Result<(), Error> {
        let result = self.dispatch_mouse(viewport, font, input);
        if result.is_err() { self.loaded.tree.nodes().take_press(); }
        if result.is_err() || matches!(input.action(), MouseAction::Release { .. }) {
            self.scripts.press_count = 0;
        }
        result
    }

    fn dispatch_mouse(&mut self, viewport: Viewport, font: &mut impl Font, input: MouseInput) -> Result<(), Error> {
        let target = match self.hit_test(viewport, font, input.x(), input.y())? {
            Some(node) => node.get() as usize,
            None => {
                let metrics = self.viewport(viewport, font)?;
                if (0.0..f64::from(viewport.width)).contains(&input.x())
                    && (0.0..f64::from(viewport.height)).contains(&input.y())
                    && (input.x() >= f64::from(metrics.client_width) || input.y() >= f64::from(metrics.client_height)) {
                    return Err(Error::Unsupported("scrollbar mouse input"));
                }
                self.document_element()?
            }
        };
        self.scroll.invalidate();
        let offset = self.scripts.position().get();
        let send = |target, kind, count| {
            let event = MouseEvent {
                kind,
                client_x: input.x().floor() as i32,
                client_y: input.y().floor() as i32,
                button: 0,
                buttons: u16::from(kind == MouseKind::Down),
                detail: i32::from(count),
            };
            self.scripts.event(self.cx, |cx| {
                // There are no default actions here. Canceling a mouse event
                // does not suppress delivery of subsequent mouse events.
                web_api_dom::dispatch_mouse_at(cx, target, event, offset.x, offset.y)?;
                Ok(())
            })
        };
        match input.action() {
            MouseAction::Move => send(target, MouseKind::Move, 0)?,
            MouseAction::Press { click_count } => {
                self.loaded.tree.nodes().begin_press(target)?;
                send(target, MouseKind::Down, click_count)?;
                self.scripts.press_count = click_count;
            }
            MouseAction::Release { .. } => {
                let count = self.scripts.press_count;
                let released = self.loaded.tree.node(target)?.key();
                send(target, MouseKind::Up, count)?;
                if let Some(down) = self.loaded.tree.nodes().take_press() && count != 0 {
                    let Some(up) = self.target_position(released)? else { return Ok(()) };
                    let common = self.common_ancestor(down, up)?;
                    let clicked = self.loaded.tree.node(common)?.key();
                    send(common, MouseKind::Click, count)?;
                    if count == 2 && let Some(position) = self.target_position(clicked)? {
                        send(position, MouseKind::DoubleClick, count)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Deliver pixel wheel input and apply uncanceled motion to this viewport.
    ///
    /// Use the same face as [`Self::viewport`]. Input outside the client area
    /// scrolls without a wheel event. Passive-only paths see the new offset.
    /// Blocking listeners can cancel before scrolling. A changed pixel offset
    /// fires a bubbling document scroll event after wheel listeners and jobs.
    /// Motion is bounded by the extent at hit testing and clamped again after
    /// listeners can change layout. The primary button sequence is independent
    /// of wheel delivery.
    ///
    /// ```
    /// # fn advance(page: &mut web_page::Page<'_>, font: &mut impl web_page::text::Font)
    /// #     -> Result<(), web_page::Error> {
    /// let view = web_page::Viewport { width: 800, height: 600, scale: 1 };
    /// let input = web_protocol::WheelInput::new(20.75, 10.375, 0., 200.).unwrap();
    /// page.wheel(view, font, input)?;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// Reports invalid viewports, layout failures, host failures and execution
    /// stops. Completed listener effects and committed scrolls are preserved.
    pub fn wheel(&mut self, viewport: Viewport, font: &mut impl Font, input: WheelInput) -> Result<(), Error> {
        let frame = self.frame(viewport, Some(font))?;
        let before = frame.metrics();
        let destination = frame.wheel_target(input.delta_x(), input.delta_y());
        let mut pending = true;
        if (0.0..f64::from(before.client_width)).contains(&input.x())
            && (0.0..f64::from(before.client_height)).contains(&input.y()) {
            let target = match self.hit_test(viewport, font, input.x(), input.y())? {
                Some(node) => node.get() as usize,
                None => self.document_element()?,
            };
            let event = web_api_dom::WheelInput {
                client_x: input.x().floor() as i32,
                client_y: input.y().floor() as i32,
                scroll_x: before.x, scroll_y: before.y,
                delta_x: input.delta_x(), delta_y: input.delta_y(),
            };
            self.scroll.invalidate();
            self.scripts.event(self.cx, |cx| {
                pending = web_api_dom::dispatch_wheel(cx, target, event, || self.scroll.apply_wheel(destination))?;
                Ok(())
            })?;
            self.viewport(viewport, font)?;
        }
        if pending { self.scroll.apply_wheel(destination); }
        let after = self.scripts.position().get();
        if (before.x, before.y) != (after.x, after.y) {
            self.scroll.invalidate();
            self.scripts.event(self.cx, web_api_dom::dispatch_scroll)?;
        }
        Ok(())
    }

    fn target_position(&self, key: NonZeroU32) -> Result<Option<usize>, Error> {
        for number in 1..self.loaded.tree.count() {
            scripts::poll(self.cx)?;
            let node = self.loaded.tree.node(number)?;
            if node.key() == key {
                return Ok(matches!(&*node.data(), Data::Element(_)).then_some(number));
            }
        }
        Ok(None)
    }

    fn common_ancestor(&self, a: usize, b: usize) -> Result<usize, Error> {
        // Preorder subtree ranges are half-open. Only ancestors of the
        // earlier node can contain the later one.
        let mut ancestor = a.min(b);
        while ancestor != 0 {
            scripts::poll(self.cx)?;
            let node = self.loaded.tree.node(ancestor)?;
            if b.max(a) < node.end() { return Ok(ancestor); }
            ancestor = node.parent().filter(|&p| p < ancestor).ok_or(Error::Limit)?;
        }
        Err(Error::Limit)
    }

    fn document_element(&self) -> Result<usize, Error> {
        for child in self.loaded.tree.nodes().children(0)? {
            scripts::poll(self.cx)?;
            let (number, node) = child?;
            if matches!(&*node.data(), Data::Element(element) if element.tag == "html") {
                return Ok(number);
            }
        }
        Err(Error::Failed("missing document element"))
    }
}
