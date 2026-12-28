// Adapted from Ladybird's painting/rasterize.rs and Compositor/core/messages.rs.
// Copyright (c) 2026-present, the Ladybird developers.
// SPDX-License-Identifier: BSD-2-Clause
// See LICENSE.ladybird.

/// cbindgen:ignore
mod local {
    use crate::painting::drawn_image::DrawnImage;
    use crate::render_state::{BegunRead, DocumentHost};
    use core::ffi::c_void;
    use libcompositing_rust::display_list::canvas_2d_replay::local_canvas;
    use libcompositing_rust::display_list::commands::CanvasId;
    use libcompositing_rust::display_list::raster_caches::RasterCaches;
    use libcompositing_rust::display_list::replay::{
        CompositedContexts, ReplayCanvas, ReplayFrame, ReplaySelection, ResolvedCompositedContext,
        replay_display_list,
    };
    use libcompositing_rust::display_list::storage::DisplayListStorage;
    use libcompositing_rust::host::replay::FfiRasterPainter;
    use libgfx_rust::{FloatMatrix4x4, FloatRect, IntRect};
    use libgfx_rust::font::FontHandle;
    use libgfx_rust::image_frame::ImageFrameHandle;

    #[repr(C)]
    pub struct ChildFrame {
        id: u64,
        surface: *mut c_void,
        width: i32,
        height: i32,
        cut: Option<unsafe extern "C" fn(*mut c_void, f32, f32, f32, f32)>,
    }

    struct Children<'a>(&'a [ChildFrame]);

    impl Children<'_> {
        fn frame(&self, id: u64) -> Option<&ChildFrame> {
            let child = self.0.iter().find(|frame| frame.id == id)?;
            if child.surface.is_null() || child.width <= 0 || child.height <= 0 {
                return None;
            }
            Some(child)
        }
    }

    impl CompositedContexts for Children<'_> {
        fn resolve(&self, id: u64, dst: FloatRect, _: &FloatMatrix4x4, _: IntRect) -> Option<ResolvedCompositedContext> {
            let child = self.frame(id)?;
            if let Some(cut) = child.cut {
                // SAFETY: the caller lends the placement callback and context only for this replay.
                unsafe { cut(child.surface, dst.x, dst.y, dst.width, dst.height) };
                return None;
            }
            let rect = FloatRect::new(0., 0., child.width as f32, child.height as f32);
            Some(ResolvedCompositedContext {
                surface: child.surface,
                content_rect: rect,
                held_content_rect: rect,
            })
        }
    }

    /// Replays a recording with its fonts and images synchronously. A whole-document
    /// capture starts at the origin. A viewport frame uses live scroll offsets.
    /// Returns false for missing or unsupported resources before painting.
    ///
    /// # Safety
    ///
    /// On the document thread, pass the live document host and its current read
    /// scope. The caller exclusively lends a CPU painter with valid callbacks,
    /// context and target for this call. Register each borrowed Gfx::Font
    /// or Gfx::DecodedImageFrame under its ID with the painter or return
    /// false. For every local frame, lend its live, flushed CPU
    /// PaintingSurface and dimensions under its navigable ID until
    /// replay returns. A remote frame instead lends a cut callback
    /// with its exclusive placement context in the surface field.
    /// Callbacks must not reenter the document.
    // SAFETY: The probe owns this symbol and declares the same ABI in local-raster.cpp.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn lb_local_raster_frame(
        host: &DocumentHost,
        read: &BegunRead,
        painter: &mut FfiRasterPainter,
        whole_document: bool,
        children: ak::Span<'_, ChildFrame>,
        resources: *mut c_void,
        add_font: unsafe extern "C" fn(*mut c_void, u64, *const c_void) -> bool,
        add_frame: unsafe extern "C" fn(*mut c_void, u64, *const c_void) -> bool,
    ) -> bool {
        let children = Children(children.as_slice());
        replay(host, read, painter, whole_document, &children, |id, font| {
            // SAFETY: The recording keeps the font live across the callback,
            // and the caller supplies the registration context for this call.
            unsafe { add_font(resources, id, font.as_raw()) }
        }, |id, frame| {
            // SAFETY: The recording holds the frame until registration returns.
            unsafe { add_frame(resources, id, frame.as_raw()) }
        })
    }

    fn replay(
        host: &DocumentHost,
        read: &BegunRead,
        painter: &mut FfiRasterPainter,
        whole_document: bool,
        children: &Children<'_>,
        mut register_font: impl FnMut(u64, &FontHandle) -> bool,
        mut register_frame: impl FnMut(u64, &ImageFrameHandle) -> bool,
    ) -> bool {
        let recording = crate::painting::ffi::read_arena(host, read, (), |arena, ()| {
            arena.paint_state().last_recording.clone()
        });
        let Some(recording) = recording else {
            return false;
        };
        let Some(tree) = &recording.visual_context_tree else {
            return false;
        };
        let storage = DisplayListStorage::recorded(&recording.display_list(), tree.clone());
        let resources = storage.summary();
        let mut filter_draws_image = false;
        tree.for_each_effects_filter_image_frame_id(&mut |_| filter_draws_image = true);
        if filter_draws_image
            || !resources.vector_image_ids.is_empty()
            || !resources.video_sink_handles.is_empty()
            || resources.canvas_ids.iter().any(|id| local_canvas::surface(CanvasId(*id)).is_none())
            || resources.composited_context_ids.iter().any(|&id| children.frame(id).is_none())
        {
            return false;
        }

        for id in &resources.font_ids {
            let Some(font) = recording.resources.fonts.get(id) else {
                return false;
            };
            if !register_font(*id, font) {
                return false;
            }
        }

        for id in &resources.image_frame_ids {
            let Some(DrawnImage::Frame(frame)) = recording.resources.images.get(id) else {
                return false;
            };
            if frame.id() != *id || !register_frame(*id, frame) {
                return false;
            }
        }

        let scroll = host.scroll_state();
        let mut frame = ReplayFrame::unscrolled(0);
        frame.current_canvas_surface = &local_canvas::surface;
        frame.composited_contexts = children;
        if !whole_document {
            frame.scroll_offsets = scroll.device_offsets();
        }
        replay_display_list(
            tree,
            &storage,
            recording.root_group_color,
            &frame,
            ReplaySelection::default(),
            ReplayCanvas::new(painter.start, painter, &mut RasterCaches::default()),
        );
        true
    }
}
