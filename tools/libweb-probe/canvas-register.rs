
mod local_canvas {
    use super::PaintingSurface;
    use libcompositing_rust::display_list::canvas_2d_replay::local_canvas;

    /// Return an ID for a live page-thread surface, or zero on exhaustion.
    ///
    /// # Safety
    /// The caller holds a strong reference to this surface and releases the ID
    /// before dropping the reference, on the same thread.
    // SAFETY: The static facade is the only caller and declares this exact ABI.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn lb_register_canvas(surface: *const PaintingSurface) -> u64 {
        // SAFETY: The caller keeps the surface alive during registration.
        let held = unsafe { PaintingSurface::retained_from_ffi(surface) };
        local_canvas::register(held).map_or(0, |id| id.0)
    }
}
