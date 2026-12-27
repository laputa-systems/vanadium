
// Adapted from Ladybird's canvas_2d/host.rs and canvas_2d_contexts.rs.
// Copyright (c) 2026-present, the Ladybird developers.
// SPDX-License-Identifier: BSD-2-Clause
// See LICENSE.ladybird.

/// cbindgen:ignore
pub(crate) mod local {
    use super::{AlphaType, CanvasId, Cell, ColorSpace, FontHandle, FontResourceId, ImageFrameHandle,
        ImageFrameResourceId, IntRect, IntSize, NonNull, PendingBatch, RefCell, Transport,
        VideoFrameHold, c_void, is_valid_canvas_2d_size};
    use libcompositing_rust::display_list::canvas_2d_replay::{Canvas2DPixelWrite, Canvas2DState, local_canvas};
    use libcompositing_rust::display_list::validate::validate_canvas_2d_tape;
    use libcompositing_rust::host::replay::FfiRasterPainter;

    type Add = unsafe extern "C" fn(*mut c_void, u64, *const c_void) -> bool;
    type Draw = unsafe extern "C" fn(*mut c_void, &mut FfiRasterPainter, *mut c_void, Add, Add) -> bool;

    unsafe extern "C" {
        unsafe fn lb_canvas_create(width: i32, height: i32, alpha: bool) -> *mut c_void;
        unsafe fn lb_register_canvas(surface: *const c_void) -> u64;
        unsafe fn lb_canvas_release(surface: *mut c_void);
        unsafe fn lb_canvas_draw(surface: *mut c_void, batch: *mut c_void, draw: Draw) -> bool;
        unsafe fn lb_canvas_put_frame(surface: *mut c_void, frame: *const c_void, x: i32, y: i32) -> bool;
        unsafe fn lb_canvas_put_pixels(surface: *mut c_void, data: *const u32, x: i32, y: i32, w: i32, h: i32) -> bool;
        unsafe fn lb_canvas_snapshot(surface: *mut c_void, x: i32, y: i32, w: i32, h: i32, straight: bool) -> *mut c_void;
    }

    struct Surface {
        id: CanvasId,
        ptr: NonNull<c_void>,
    }

    impl Drop for Surface {
        fn drop(&mut self) {
            local_canvas::release(self.id);
            // SAFETY: The registration held a weak reference. This releases the one owned strong reference.
            unsafe { lb_canvas_release(self.ptr.as_ptr()) };
        }
    }

    #[derive(Default)]
    pub(crate) struct SoftwareCanvas {
        surface: RefCell<Option<Surface>>,
        state: RefCell<Canvas2DState>,
        fonts: RefCell<Vec<FontHandle>>,
        frames: RefCell<Vec<ImageFrameHandle>>,
        failed: Cell<bool>,
    }

    impl SoftwareCanvas {
        fn fail(&self) {
            self.failed.set(true);
            if let Some(id) = self.canvas_id() {
                local_canvas::release(id);
            }
        }
    }

    struct Batch<'a> {
        canvas: &'a SoftwareCanvas,
        surface: NonNull<c_void>,
        bytes: &'a [u8],
    }

    unsafe extern "C" fn play(batch: *mut c_void, painter: &mut FfiRasterPainter,
        resources: *mut c_void, add_font: Add, add_frame: Add) -> bool {
        // SAFETY: lb_canvas_draw calls once with the lent batch and fresh painter resources.
        let batch = unsafe { &*batch.cast::<Batch<'_>>() };
        let canvas = batch.canvas;
        for font in canvas.fonts.borrow().iter() {
            // SAFETY: The canvas owns each borrowed font until the draw returns.
            if !unsafe { add_font(resources, font.id().0, font.as_raw()) } {
                return false;
            }
        }
        let frames = canvas.frames.borrow();
        for frame in frames.iter() {
            // SAFETY: Each live frame is registered for the duration of this draw.
            if !unsafe { add_frame(resources, frame.id(), frame.as_raw()) } {
                return false;
            }
        }
        let mut state = canvas.state.borrow_mut();
        let ok = Cell::new(true);
        state.play_tape(batch.bytes, painter, |_, _| None, |id| {
            let source = local_canvas::surface(id);
            if source.is_none() { ok.set(false); }
            source
        }, |write| {
            let target = batch.surface.as_ptr();
            let written = match write {
                Canvas2DPixelWrite::PutImageFrame(id, pos) => {
                    frames.iter().find(|frame| frame.id() == id.0).is_some_and(|frame| {
                        // SAFETY: Both objects stay live for this synchronous copy.
                        unsafe { lb_canvas_put_frame(target, frame.as_raw(), pos.x, pos.y) }
                    })
                }
                Canvas2DPixelWrite::PutPixels { pixels, position, size, color_space } => {
                    let area = i64::from(size.width) * i64::from(size.height);
                    is_valid_canvas_2d_size(size) && area == pixels.len() as i64
                        && color_space == ColorSpace::Srgb &&
                        // SAFETY: One RGBA word per pixel, lent only for this call.
                        unsafe { lb_canvas_put_pixels(target, pixels.as_ptr(), position.x, position.y, size.width, size.height) }
                }
            };
            if !written { ok.set(false); }
        });
        state.finish_local_draw(painter);
        ok.get()
    }

    impl Transport for SoftwareCanvas {
        type Font = FontHandle;
        type ImageFrame = ImageFrameHandle;
        type VideoFrameHold = VideoFrameHold;

        fn create_context(&self, size: IntSize, alpha: bool, _: bool, color: ColorSpace) -> bool {
            if self.canvas_id().is_some() || !is_valid_canvas_2d_size(size) || color != ColorSpace::Srgb {
                return false;
            }
            // SAFETY: The constructor takes values and returns one owned surface or null.
            let Some(ptr) = NonNull::new(unsafe { lb_canvas_create(size.width, size.height, alpha) }) else {
                return false;
            };
            // SAFETY: The strong reference lives through registration and belongs to Surface thereafter.
            let id = unsafe { lb_register_canvas(ptr.as_ptr()) };
            if id == 0 {
                // SAFETY: No registration exists and we own the only reference.
                unsafe { lb_canvas_release(ptr.as_ptr()) };
                return false;
            }
            self.surface.replace(Some(Surface { id: CanvasId(id), ptr }));
            true
        }

        fn canvas_id(&self) -> Option<CanvasId> {
            self.surface.borrow().as_ref().map(|surface| surface.id)
        }

        fn destroy_context(&self) {
            self.surface.take();
        }

        fn append_command(&self, _: Option<CanvasId>, write: impl FnOnce(&mut Vec<u8>)) {
            let mut bytes = Vec::new();
            write(&mut bytes);
            if self.failed.get() { return; }
            let Some(ptr) = self.surface.borrow().as_ref().map(|s| s.ptr) else { return; };
            let mut batch = Batch { canvas: self, surface: ptr, bytes: &bytes };
            if validate_canvas_2d_tape(&bytes).is_err() ||
                // SAFETY: The painter finishes synchronously, without reentering the page.
                !unsafe { lb_canvas_draw(ptr.as_ptr(), (&raw mut batch).cast(), play) } {
                self.fail();
            }
            self.fonts.borrow_mut().clear();
            self.frames.borrow_mut().clear();
        }

        fn add_font(&self, font: &FontHandle) -> FontResourceId {
            let mut fonts = self.fonts.borrow_mut();
            if !self.failed.get() && !fonts.iter().any(|f| f.id() == font.id()) {
                fonts.push(font.clone());
            }
            FontResourceId(font.id().0)
        }

        fn add_image_frame(&self, frame: &ImageFrameHandle) -> ImageFrameResourceId {
            let mut frames = self.frames.borrow_mut();
            if !self.failed.get() && !frames.iter().any(|f| f.id() == frame.id()) {
                frames.push(frame.clone());
            }
            ImageFrameResourceId(frame.id())
        }

        fn retain_video_frame_hold(&self, _: &VideoFrameHold) { self.fail(); }
        fn record_present(&self) {}
        fn pending_batch(&self) -> PendingBatch { PendingBatch::default() }
        fn flush(&self) {}

        fn read_back_pixels(&self, rect: IntRect, alpha: AlphaType, color: ColorSpace) -> Option<ImageFrameHandle> {
            if self.failed.get() || color != ColorSpace::Srgb {
                return None;
            }
            let surface = self.surface.borrow();
            let target = surface.as_ref()?.ptr.as_ptr();
            // SAFETY: The canvas retains the surface. The facade bounds the allocation and copies the rectangle.
            let frame = unsafe {
                lb_canvas_snapshot(target, rect.x, rect.y, rect.width, rect.height, alpha == AlphaType::Unpremultiplied)
            };
            // SAFETY: A successful copy transfers one owned frame, independent of subsequent draws.
            NonNull::new(frame).map(|p| unsafe { ImageFrameHandle::adopt(p.as_ptr()) })
        }
    }
}
