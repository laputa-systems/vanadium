
/// Canvas IDs on the page thread. The painter owns the strong references.
/// cbindgen:ignore
pub mod local_canvas {
    use super::{CanvasId, OpaqueSurface};
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;
    use std::rc::{Rc, Weak};

    thread_local! {
        static NEXT: Cell<u64> = const { Cell::new(1) };
        static SURFACES: RefCell<BTreeMap<u64, Weak<dyn std::any::Any>>> = const { RefCell::new(BTreeMap::new()) };
    }

    /// Borrow a surface that the local painter keeps alive until `release`.
    pub fn register(surface: OpaqueSurface) -> Option<CanvasId> {
        let id = NEXT.with(|next| {
            let id = next.get();
            next.set(id.checked_add(1)?);
            Some(id)
        })?;
        SURFACES.with_borrow_mut(|surfaces| surfaces.insert(id, Rc::downgrade(&surface)));
        Some(CanvasId(id))
    }

    /// Retain a registered surface for the duration of replay.
    pub fn surface(id: CanvasId) -> Option<OpaqueSurface> {
        SURFACES.with_borrow(|surfaces| surfaces.get(&id.0)?.upgrade())
    }

    /// Stop resolving this ID before dropping the painter's strong reference.
    pub fn release(id: CanvasId) {
        SURFACES.with_borrow_mut(|surfaces| surfaces.remove(&id.0));
    }
}

impl Canvas2DState {
    /// Finish the short-lived CPU painter. The next draw restores the saved states on a new painter.
    pub fn finish_local_draw(&mut self, painter: &mut impl ReplayPainter) {
        self.take_from_painter(painter);
    }
}
