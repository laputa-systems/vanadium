
pub(crate) fn decode_local_frame(bytes: &[u8]) -> Option<ImageFrameHandle> {
    unsafe extern "C" {
        unsafe fn lb_local_image(bytes: *const u8, size: usize) -> *mut c_void;
    }
    // SAFETY: the synchronous decoder borrows the slice only for this call.
    let frame = NonNull::new(unsafe { lb_local_image(bytes.as_ptr(), bytes.len()) })?;
    // SAFETY: the facade transfers one owned Gfx::DecodedImageFrame on success.
    Some(unsafe { ImageFrameHandle::adopt(frame.as_ptr()) })
}

pub(crate) fn local_bitmap(vm: &Vm, frame: ImageFrameHandle) -> NonNull<c_void> {
    let natural_size = (frame.width(), frame.height());
    let clients = Rc::new(ImageClients::default());
    let image = bitmap_image::create(
        clients.clone(), Some(frame), natural_size, false, 1, true, AnonymousBuffer::empty(),
    );
    let facts = facts(DecodedImageKind::Bitmap, natural_size, Rc::as_ptr(&image).cast());
    into_raw(DECODED_IMAGE_DATA_CLASS.allocate(vm, |_| DecodedImageData {
        facts,
        clients,
        content: Content::Bitmap(image),
    }))
}
