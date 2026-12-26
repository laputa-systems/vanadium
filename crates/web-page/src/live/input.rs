//! Mouse targeting for normal-flow layout in one window.

use super::{Error, Font, Page, Viewport};
use crate::scripts::{self, Press};
use web_api_dom::{MouseInput as MouseEvent, MouseKind};
use web_dom::Data;
use web_protocol::{MouseAction, MouseInput};

impl Page<'_> {
    /// Deliver primary mouse input at a CSS pixel position in this window.
    /// Use the same face as [Self::viewport]. The font must not run page code.
    /// Each event runs its own job checkpoint. Delivery grants no browser permissions.
    ///
    /// A nonzero press count produces a click at the deepest common ancestor
    /// of the press and release targets. A count of two also produces dblclick.
    ///
    /// # Errors
    /// Fails before dispatch for invalid viewports, scrollbar input,
    /// unsupported hit geometry, and layout or font errors. Execution stops can interrupt a sequence
    /// after earlier listeners have run. An error clears any pending press.
    pub fn mouse(&mut self, viewport: Viewport, font: &mut impl Font, input: MouseInput) -> Result<(), Error> {
        let pressed = self.scripts.pressed.take();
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
                web_api_dom::dispatch_mouse(cx, target, event)?;
                Ok(())
            })
        };
        match input.action() {
            MouseAction::Move => {
                send(target, MouseKind::Move, 0)?;
                self.scripts.pressed = pressed;
            }
            MouseAction::Press { click_count } => {
                send(target, MouseKind::Down, click_count)?;
                self.scripts.pressed = Some(Press { target, count: click_count });
            }
            MouseAction::Release { .. } => {
                let count = pressed.as_ref().map_or(0, |press| press.count);
                send(target, MouseKind::Up, count)?;
                if let Some(press) = pressed && count != 0 {
                    let common = self.common_ancestor(press.target, target)?;
                    send(common, MouseKind::Click, count)?;
                    if count == 2 { send(common, MouseKind::DoubleClick, count)?; }
                }
            }
        }
        Ok(())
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
