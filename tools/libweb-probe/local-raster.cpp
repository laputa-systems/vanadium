/*
 * Surface setup adapted from Services/Compositor/CompositorState.cpp.
 * Copyright (c) 2026-present, the Ladybird developers.
 * SPDX-License-Identifier: BSD-2-Clause
 * See LICENSE.ladybird.
 */

#include <Compositor/DisplayListRasterCache.h>
#include <Compositor/PaintingSurface.h>
#include <Compositor/SkiaBackendContext.h>
#include <Compositor/SkiaPainter.h>
#include <LibGfx/Bitmap.h>
#include <LibGfx/Font/Font.h>
#include <LibWeb/DOM/Document.h>
#include <LibWeb/HTML/PaintConfig.h>
#include <LibWeb/Layout/NodeArena.h>
#include <LibWeb/Layout/RenderDocument.h>
#include "raster.h"

extern "C" bool lb_local_raster_frame(Web::Layout::RustFFI::DocumentHost const*, Web::Layout::BegunRead const*,
    Compositing::RustFFI::FfiRasterPainter*, bool, void*, bool (*)(void*, uint64_t, void const*));

extern "C" {
static bool add_font(void* context, uint64_t id, void const* font)
{
    auto& fonts = *static_cast<Compositor::DrawnFonts*>(context);
    return fonts.add(*static_cast<Gfx::Font const*>(font)).value() == id;
}
}

bool rasterize(Web::DOM::Document& document, uint8_t* output)
{
    return rasterize_at(document, output, LB_WIDTH, LB_HEIGHT, false);
}

bool rasterize_at(Web::DOM::Document& document, uint8_t* output, int width, int height, bool whole_document)
{
    Web::Layout::ForcedReadScope read { document };
    document.update_layout(Web::DOM::UpdateLayoutReason::RasterizeElement);
    Web::HTML::PaintConfig config { .records_whole_document = whole_document };
    if (whole_document)
        config.canvas_fill_rect = Gfx::IntRect { 0, 0, width, height };
    if (!document.has_committed_viewport_box()
        || !document.record_display_list(read, config, Web::Painting::PaintCommandCacheMode::ReadOnly))
        return false;
    auto bitmap = Gfx::Bitmap::create(Gfx::BitmapFormat::BGRA8888,
        Gfx::AlphaType::Premultiplied, { width, height });
    if (bitmap.is_error())
        return false;

    auto surface = Gfx::PaintingSurface::wrap_bitmap(*bitmap.value());
    Compositor::DrawnFonts fonts;
    Compositor::DisplayListRasterCache cache;
    Compositor::DisplayListPainterResources resources { nullptr, fonts, cache };
    Compositing::RustFFI::CanvasAtStart start { Gfx::FloatMatrix4x4::identity(), surface->rect(), false };
    {
        Compositor::SkiaPainter painter { *surface, start, resources, {} };
        auto callbacks = painter.raster_painter();
        if (!lb_local_raster_frame(document.layout_node_arena().host(), read, &callbacks, whole_document, &fonts, add_font))
            return false;
    }
    surface->flush_and_submit();
    for (int y = 0; y < height; ++y) {
        for (int x = 0; x < width; ++x) {
            auto color = bitmap.value()->get_pixel(x, y);
            *output++ = color.red();
            *output++ = color.green();
            *output++ = color.blue();
            *output++ = color.alpha();
        }
    }
    return true;
}
