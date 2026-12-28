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
#include <LibGfx/DecodedImageFrame.h>
#include <LibGfx/Font/Font.h>
#include <LibWeb/DOM/Document.h>
#ifdef LB_MANUAL_TICK
#    include <LibWeb/HTML/LocalNavigable.h>
#    include <LibWeb/HTML/NavigableContainer.h>
#    include <LibWeb/Layout/Node.h>
#    include <LibWeb/Painting/BoxViews.h>
#endif
#include <LibWeb/HTML/PaintConfig.h>
#include <LibWeb/Layout/NodeArena.h>
#include <LibWeb/Layout/RenderDocument.h>
#include "raster.h"

struct ChildFrame {
    uint64_t id;
    Gfx::PaintingSurface* surface;
    int width;
    int height;
};

struct ChildBudget {
    size_t frames { 16 };
    size_t pixels { 2u << 20 };
};

struct FrameResources {
    Compositor::DrawnFonts fonts;
    Compositor::DrawnImageFrames images;
};

using RegisterResource = bool (*)(void*, uint64_t, void const*);
extern "C" bool lb_local_raster_frame(Web::Layout::RustFFI::DocumentHost const*, Web::Layout::BegunRead const*,
    Compositing::RustFFI::FfiRasterPainter*, bool, ReadonlySpan<ChildFrame>, void*, RegisterResource, RegisterResource);

extern "C" {
static bool add_font(void* context, uint64_t id, void const* font)
{
    auto& fonts = static_cast<FrameResources*>(context)->fonts;
    return fonts.add(*static_cast<Gfx::Font const*>(font)).value() == id;
}

static bool add_frame(void* context, uint64_t id, void const* frame)
{
    auto& images = static_cast<FrameResources*>(context)->images;
    Compositing::RegisteredImageFrames frames;
    frames.register_image_frame({ Compositing::ImageFrameResourceId { id }, *static_cast<Gfx::DecodedImageFrame const*>(frame) });
    return images.take_registered({ &id, 1 }, frames);
}
}

#ifdef LB_MANUAL_TICK
#    include "local-canvas.h"
#endif

bool rasterize(Web::DOM::Document& document, uint8_t* output)
{
    return rasterize_at(document, output, LB_WIDTH, LB_HEIGHT, false);
}

static bool paint(Web::DOM::Document& document, Gfx::PaintingSurface& surface, bool whole_document, [[maybe_unused]] ChildBudget& budget)
{
    Web::Layout::ForcedReadScope read { document };
    document.update_layout(Web::DOM::UpdateLayoutReason::RasterizeElement);
    Web::HTML::PaintConfig config { .records_whole_document = whole_document };
    if (whole_document)
        config.canvas_fill_rect = surface.rect();
    if (!document.has_committed_viewport_box()
        || !document.record_display_list(read, config, Web::Painting::PaintCommandCacheMode::ReadOnly))
        return false;
    Vector<ChildFrame> frames;
#ifdef LB_MANUAL_TICK
    Vector<NonnullRefPtr<Gfx::PaintingSurface>> surfaces;
    for (auto container : Web::HTML::all_navigable_containers()) {
        if (&container->document() != &document)
            continue;
        auto* layout = container->layout_node(read);
        if (!layout || !Web::Painting::is_navigable_container_viewport_paintable(*layout))
            continue;
        auto content = Web::HTML::content_navigable(*container);
        if (!content || content->has_been_destroyed())
            continue;
        auto* local = as_if<Web::HTML::LocalNavigable>(content.ptr());
        if (!local || local->id().namespace_id != Web::HTML::CrossProcessId::in_process_namespace_id)
            return false;
        auto child = local->active_document();
        if (!child || child->is_render_blocked() || !document.origin().is_same_origin(child->origin()))
            return false;
        auto size = local->viewport_size_in_device_pixels();
        if (size.is_empty())
            continue;
        auto pixels = static_cast<u64>(size.width()) * size.height();
        if (!budget.frames || pixels > budget.pixels || size.width() > 8192 || size.height() > 8192)
            return false;
        --budget.frames;
        budget.pixels -= pixels;
        auto target = Gfx::PaintingSurface::try_create_with_size(size, Gfx::BitmapFormat::BGRA8888, Gfx::AlphaType::Premultiplied);
        if (target.is_error() || !paint(*child, *target.value(), false, budget))
            return false;
        frames.append(ChildFrame { local->id().local_id, target.value().ptr(), size.width(), size.height() });
        surfaces.append(target.release_value());
    }
#endif
    FrameResources drawn;
    Compositor::DisplayListRasterCache cache;
    Compositor::DisplayListPainterResources resources { nullptr, drawn.fonts, cache, &drawn.images };
    Compositing::RustFFI::CanvasAtStart start { Gfx::FloatMatrix4x4::identity(), surface.rect(), false };
    {
        Compositor::SkiaPainter painter { surface, start, resources, {} };
        auto callbacks = painter.raster_painter();
        if (!lb_local_raster_frame(document.layout_node_arena().host(), read, &callbacks, whole_document, frames.span(), &drawn, add_font, add_frame))
            return false;
    }
    surface.flush_and_submit();
    return true;
}

bool rasterize_at(Web::DOM::Document& document, uint8_t* output, int width, int height, bool whole_document)
{
    auto bitmap = Gfx::Bitmap::create(Gfx::BitmapFormat::BGRA8888,
        Gfx::AlphaType::Premultiplied, { width, height });
    if (bitmap.is_error())
        return false;

    auto surface = Gfx::PaintingSurface::wrap_bitmap(*bitmap.value());
    ChildBudget budget;
    if (!paint(document, *surface, whole_document, budget))
        return false;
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
