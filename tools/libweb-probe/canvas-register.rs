
mod local_canvas {
    use super::PaintingSurface;
    use libcompositing_rust::display_list::canvas_2d_replay::local_canvas;

    /// Return an ID for a live page-thread surface, or zero on exhaustion.
    ///
    /// # Safety
    /// Pass the non-null, aligned pointer to a live `Rc<PaintingSurface>`
    /// returned by the donor's `PaintingSurface::into_ffi`. The caller owns
    /// one strong reference and releases the ID on this thread before
    /// dropping it. Registration retains a temporary second reference.
    // SAFETY: The static facade is the only caller and declares this exact ABI.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn lb_register_canvas(surface: *const PaintingSurface) -> u64 {
        // SAFETY: The caller keeps the surface alive during registration.
        let held = unsafe { PaintingSurface::retained_from_ffi(surface) };
        local_canvas::register(held).map_or(0, |id| id.0)
    }
}
