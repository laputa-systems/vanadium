//! Mouse targeting for normal-flow layout in one window.

use super::{Error, Font, Page, Viewport};
use crate::scripts::{Press, poll};
use web_api_dom::{MouseInput as MouseEvent, MouseKind, dispatch_mouse};
use web_dom::Data;
use web_protocol::{MAX_PIXELS, MouseAction, MouseInput};

impl Page<'_> {
    /// Hit-test the current layout in CSS pixels and deliver primary mouse
    /// input in this window. The font must not run page code. Each event
    /// runs its own job checkpoint. Delivery grants no browser permissions.
    ///
    /// A nonzero press count produces a click at the deepest common ancestor
    /// of the press and release targets. A count of two also produces dblclick.
    ///
    /// # Errors
    /// Fails before dispatch for invalid viewports, unsupported hit geometry,
    /// and layout or font errors. Execution stops can interrupt a sequence
    /// after earlier listeners have run. An error clears any pending press.
    pub fn mouse(&mut self, viewport: Viewport, font: &mut impl Font, input: MouseInput) -> Result<(), Error> {
        let pressed = self.scripts.pressed.take();
        poll(self.cx)?;
        let area = u64::from(viewport.width) * u64::from(viewport.height);
        if area == 0 || area > MAX_PIXELS as u64 || viewport.scale == 0 { return Err(Error::Limit); }
        let target = self.hit_test(viewport, font, input)?;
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
                dispatch_mouse(cx, target, event)?;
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
            poll(self.cx)?;
            let node = self.loaded.tree.node(ancestor)?;
            if b.max(a) < node.end() { return Ok(ancestor); }
            ancestor = node.parent().filter(|&p| p < ancestor).ok_or(Error::Limit)?;
        }
        Err(Error::Limit)
    }

    fn hit_test(&mut self, view: Viewport, font: &mut impl Font, input: MouseInput) -> Result<usize, Error> {
        let layout = self.layout_with_text(view, font)?;
        let tree = &self.loaded.tree;
        let x = input.x();
        let y = input.y();
        if (0.0..f64::from(view.width)).contains(&x) && (0.0..f64::from(view.height)).contains(&y) {
            for rect in layout.boxes().iter().rev() {
                poll(self.cx)?;
                if (rect.x..rect.x + rect.width).contains(&x) && (rect.y..rect.y + rect.height).contains(&y) {
                    let number = usize::try_from(rect.node).map_err(|_| Error::Limit)?;
                    // Layout exposes block borders but no fragment rectangles.
                    // Check the hit block for inline children before delivering.
                    let viewport = web_css::Viewport { width: view.width, height: view.height };
                    self.loaded.styles.begin_layout();
                    for child in tree.nodes().children(number)? {
                        poll(self.cx)?;
                        let (i, _) = child?;
                        if self.loaded.styles.resolve(tree, i, None, viewport)?
                            .is_some_and(|style| style.display == web_css::Display::Inline) {
                            return Err(Error::Unsupported("inline mouse target"));
                        }
                    }
                    return Ok(number);
                }
            }
        }
        for child in tree.nodes().children(0)? {
            poll(self.cx)?;
            let (number, node) = child?;
            if matches!(&*node.data(), Data::Element(element) if element.tag == "html") {
                return Ok(number);
            }
        }
        Err(Error::Failed("missing document element"))
    }
}
