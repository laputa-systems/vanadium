/*
 * CPU painting adapted from Services/Compositor/CanvasHost.cpp.
 * Copyright (c) 2026-present, the Ladybird developers.
 * SPDX-License-Identifier: BSD-2-Clause
 * See LICENSE.ladybird.
 */

#include <AK/Stream.h>
#include <LibCore/AnonymousBuffer.h>
#include <LibGfx/ImageFormats/JPEGWriter.h>
#include "requests.h"

extern "C" {

using ReplayCanvas = bool (*)(void*, Compositing::RustFFI::FfiRasterPainter*, void*, RegisterResource, RegisterResource);
Gfx::PaintingSurface* lb_canvas_create(int width, int height, bool alpha);
void lb_canvas_release(Gfx::PaintingSurface* surface);
bool lb_canvas_draw(Gfx::PaintingSurface* surface, void* batch, ReplayCanvas replay);
bool lb_canvas_put_frame(Gfx::PaintingSurface* surface, Gfx::DecodedImageFrame const* frame, int x, int y);
bool lb_canvas_put_pixels(Gfx::PaintingSurface* surface, uint32_t const* words, int x, int y, int width, int height);
Gfx::DecodedImageFrame* lb_canvas_snapshot(Gfx::PaintingSurface* surface, int x, int y, int width, int height, bool straight);

bool lb_canvas_webp(Gfx::DecodedImageFrame const*, uint8_t, void*, lb_resource_sink);
Gfx::DecodedImageFrame* lb_canvas_blank(int width, int height);
Gfx::DecodedImageFrame* lb_canvas_blank(int width, int height)
{
    return lb_canvas_snapshot(nullptr, 0, 0, width, height, false);
}

static bool fits_canvas(int width, int height)
{
    return width > 0 && height > 0 && width <= 8192 && height <= 8192
        && static_cast<uint64_t>(width) * height <= (2u << 20);
}

Gfx::PaintingSurface* lb_canvas_create(int width, int height, bool alpha)
{
    if (!fits_canvas(width, height))
        return nullptr;
    auto format = alpha ? Gfx::BitmapFormat::BGRA8888 : Gfx::BitmapFormat::BGRx8888;
    auto bitmap = Gfx::Bitmap::create(format, Gfx::AlphaType::Premultiplied, { width, height });
    if (bitmap.is_error())
        return nullptr;
    memset(bitmap.value()->scanline_u8(0), 0, bitmap.value()->pitch() * height);
    return &Gfx::PaintingSurface::wrap_bitmap(*bitmap.value()).leak_ref();
}

void lb_canvas_release(Gfx::PaintingSurface* surface)
{
    surface->unref();
}

bool lb_canvas_draw(Gfx::PaintingSurface* surface, void* batch, ReplayCanvas replay)
{
    FrameResources drawn;
    Compositor::DisplayListRasterCache cache;
    Compositor::DisplayListPainterResources resources { nullptr, drawn.fonts, cache, &drawn.images };
    Compositing::RustFFI::CanvasAtStart start { Gfx::FloatMatrix4x4::identity(), surface->rect(), false };
    Compositor::SkiaPainter painter { *surface, start, resources, {} };
    auto callbacks = painter.raster_painter();
    return replay(batch, &callbacks, &drawn, add_font, add_frame);
}

bool lb_canvas_put_frame(Gfx::PaintingSurface* surface, Gfx::DecodedImageFrame const* frame, int x, int y)
{
    surface->write_from_bitmap(*frame->bitmap_sharing_pixels(), { x, y });
    return true;
}

bool lb_canvas_put_pixels(Gfx::PaintingSurface* surface, uint32_t const* words, int x, int y, int width, int height)
{
    if (!fits_canvas(width, height))
        return false;
    auto bitmap = Gfx::Bitmap::create_wrapper(Gfx::BitmapFormat::RGBA8888, Gfx::AlphaType::Unpremultiplied,
        { width, height }, static_cast<size_t>(width) * 4, const_cast<uint32_t*>(words));
    if (bitmap.is_error())
        return false;
    surface->write_from_bitmap(*bitmap.value(), { x, y });
    return true;
}


Gfx::DecodedImageFrame* lb_canvas_snapshot(Gfx::PaintingSurface* surface, int x, int y, int width, int height, bool straight)
{
    if (!fits_canvas(width, height))
        return nullptr;
    auto size = static_cast<size_t>(width) * height * 4;
    auto blank = canvas_callbacks().blank;
    if (!blank)
        return nullptr;
    auto fd = blank(size);
    if (fd < 0)
        return nullptr;
    auto buffer = Core::AnonymousBuffer::create_from_anon_fd(fd, size);
    if (buffer.is_error() || buffer.value().validate_backing_size().is_error())
        return nullptr;
    auto format = straight ? Gfx::BitmapFormat::RGBA8888 : Gfx::BitmapFormat::BGRA8888;
    auto alpha = straight ? Gfx::AlphaType::Unpremultiplied : Gfx::AlphaType::Premultiplied;
    if (surface) {
        auto out = Gfx::Bitmap::create_wrapper(format, alpha, { width, height },
            static_cast<size_t>(width) * 4, buffer.value().data<void>());
        if (out.is_error())
            return nullptr;
        surface->read_into_bitmap(*out.value(), { x, y });
    }
    auto frame = Gfx::DecodedImageFrame::create_over_shared_memory(buffer.release_value(), 0, { width, height }, format, alpha);
    if (frame.is_error())
        return nullptr;
    return new Gfx::DecodedImageFrame(frame.release_value());
}

static bool packed_canvas(Gfx::Bitmap const& bitmap)
{
    return fits_canvas(bitmap.width(), bitmap.height())
        && bitmap.format() == Gfx::BitmapFormat::BGRA8888 && bitmap.alpha_type() == Gfx::AlphaType::Premultiplied
        && bitmap.pitch() == static_cast<size_t>(bitmap.width()) * 4;
}

bool lb_canvas_webp(Gfx::DecodedImageFrame const* frame, uint8_t quality, void* sink, lb_resource_sink emit)
{
    auto encode = canvas_callbacks().encode_webp;
    if (!encode || !frame || !emit || quality > 100)
        return false;
    auto bitmap = frame->bitmap_sharing_pixels();
    return packed_canvas(*bitmap) && encode(bitmap->scanline_u8(0), bitmap->width(), bitmap->height(), quality, sink, emit);
}

}
ErrorOr<void> Gfx::JPEGWriter::encode(Stream& stream, Bitmap const& bitmap, Options const& options)
{
    auto encode_jpeg = canvas_callbacks().encode_jpeg;
    if (!encode_jpeg || options.icc_data.has_value() || !packed_canvas(bitmap))
        return Error::from_string_literal("expected a local sRGB canvas");
    auto emit = [](void* sink, uint8_t const* bytes, size_t size) {
        return !static_cast<Stream*>(sink)->write_until_depleted(ReadonlyBytes { bytes, size }).is_error();
    };
    if (!encode_jpeg(bitmap.scanline_u8(0), bitmap.width(), bitmap.height(), options.quality, &stream, emit))
        return Error::from_string_literal("canvas JPEG encoding failed");
    return {};
}
