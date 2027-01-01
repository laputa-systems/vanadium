/*
 * Surface setup adapted from Services/Compositor/CompositorState.cpp.
 * Copyright (c) 2026-present, the Ladybird developers.
 * SPDX-License-Identifier: BSD-2-Clause
 * See LICENSE.ladybird.
 */

#include <AK/HashMap.h>
#include <Compositor/DisplayListRasterCache.h>
#include <Compositor/PaintingSurface.h>
#include <Compositor/SkiaBackendContext.h>
#include <Compositor/SkiaPainter.h>
#include <core/SkImage.h>
#include <LibGfx/Bitmap.h>
#include <LibGfx/DecodedImageFrame.h>
#include <LibGfx/Font/Font.h>
#include <LibWeb/DOM/Document.h>
#ifdef LB_MANUAL_TICK
#    include <LibWeb/HTML/LocalNavigable.h>
#    include <LibWeb/HTML/NavigableContainer.h>
#    include <LibWeb/HTML/RemoteNavigable.h>
#    include <core/SkCanvas.h>
#    include <core/SkPaint.h>
#    include <math.h>
#    include <LibWeb/Layout/Node.h>
#    include <LibWeb/Page/Page.h>
#    include <LibWeb/Painting/BoxViews.h>
#endif
#include <LibWeb/HTML/PaintConfig.h>
#include <LibWeb/Layout/NodeArena.h>
#include <LibWeb/Layout/RenderDocument.h>
#include "raster.h"

struct ChildFrame {
    uint64_t id;
    void* surface;
    int width;
    int height;
    void (*cut)(void*, float, float, float, float) { nullptr };
};

struct ChildBudget {
    size_t frames { 16 };
    size_t pixels { 2u << 20 };
};

class FrameResources final : public Compositor::PainterResources {
public:
    RefPtr<Gfx::SkiaBackendContext> const& skia_backend_context() const override { return m_cpu; }
    Compositor::DisplayListRasterCache* raster_cache() const override { return &m_cache; }

    Gfx::Font const* font(Compositing::FontResourceId id) const override
    {
        auto it = fonts.find(id.value());
        return it == fonts.end() ? nullptr : it->value.ptr();
    }

    Optional<Compositor::DrawnImageFrame> image_frame(Compositing::ImageFrameResourceId id) const override
    {
        auto it = images.find(id.value());
        if (it == images.end())
            return {};
        return Compositor::DrawnImageFrame { &it->value, it->value.size() };
    }

    sk_sp<SkImage> image_of_image_frame(Gfx::DecodedImageFrame const& frame, Compositing::ImageFrameResourceId id) const override
    {
        return m_cache.image_for_image_frame(frame, id, m_cpu);
    }

    sk_sp<SkImage> image_of_canvas(Gfx::PaintingSurface const& surface) const override
    {
        return surface.sk_image_snapshot<sk_sp<SkImage>>();
    }

    sk_sp<SkImage> image_of_video_frame(Media::VideoSinkHandle handle, LadybirdMediaRustVideoFrame const* frame, Gfx::IntSize& size) const override
    {
        return m_cache.image_for_video_sink(handle, Compositor::RetainedVideoFrame::retain(frame), m_cpu, size);
    }

    HashMap<u64, NonnullRefPtr<Gfx::Font const>> fonts;
    HashMap<u64, Gfx::DecodedImageFrame> images;

private:
    RefPtr<Gfx::SkiaBackendContext> m_cpu;
    mutable Compositor::DisplayListRasterCache m_cache;
};

using RegisterResource = bool (*)(void*, uint64_t, void const*);
extern "C" bool lb_local_raster_frame(Web::Layout::RustFFI::DocumentHost const*, Web::Layout::BegunRead const*,
    Compositing::RustFFI::FfiRasterPainter*, bool, ReadonlySpan<ChildFrame>, void*, RegisterResource, RegisterResource);

extern "C" {
static bool add_font(void* context, uint64_t id, void const* font)
{
    auto& resource = *static_cast<Gfx::Font const*>(font);
    if (resource.id() != id)
        return false;
    static_cast<FrameResources*>(context)->fonts.set(id, resource);
    return true;
}

static bool add_frame(void* context, uint64_t id, void const* frame)
{
    auto& resource = *static_cast<Gfx::DecodedImageFrame const*>(frame);
    if (resource.id() != id)
        return false;
    static_cast<FrameResources*>(context)->images.set(id, resource);
    return true;
}
}

#ifdef LB_MANUAL_TICK
#    include "local-canvas.h"

struct Opening {
    lb_layer& layer;
    Gfx::PaintingSurface& target;
    SkColor color;
    bool invalid { false };
};

extern "C" {
static void cut_child(void* context, float x, float y, float width, float height)
{
    auto& opening = *static_cast<Opening*>(context);
    auto& layer = opening.layer;
    auto& canvas = opening.target.canvas();
    auto matrix = canvas.getLocalToDeviceAs3x3();
    auto left = x + matrix.getTranslateX();
    auto top = y + matrix.getTranslateY();
    auto bounds = canvas.getBaseLayerSize();
    if (layer.visible || !matrix.isTranslate() || width != layer.width || height != layer.height
        || !isfinite(left) || !isfinite(top) || left != floorf(left) || top != floorf(top)) {
        opening.invalid = true;
        return;
    }
    if (left >= bounds.width() || top >= bounds.height() || left + width <= 0 || top + height <= 0)
        return;
    layer.left = static_cast<int32_t>(left);
    layer.top = static_cast<int32_t>(top);
    layer.visible = 1;
    SkPaint paint;
    paint.setColor(opening.color);
    canvas.drawRect(SkRect::MakeXYWH(x, y, width, height), paint);
}
}
#else
struct Opening;
#endif

bool rasterize(Web::DOM::Document& document, uint8_t* output)
{
    return rasterize_at(document, output, LB_WIDTH, LB_HEIGHT, false);
}

static bool paint(Web::DOM::Document& document, Gfx::PaintingSurface& surface, bool whole_document, [[maybe_unused]] ChildBudget& budget, [[maybe_unused]] Opening* opening = nullptr)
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
        if (auto* remote = as_if<Web::HTML::RemoteNavigable>(content.ptr())) {
            auto context = remote->compositor_context_id();
            if (!opening || !context.has_value() || !budget.frames)
                return false;
            auto& layer = opening->layer;
            auto size = document.page().css_to_device_rect({ {}, Web::Painting::content_size(*layout) }).size();
            if (size.width().value() != static_cast<int>(layer.width) || size.height().value() != static_cast<int>(layer.height))
                return false;
            --budget.frames;
            frames.append(ChildFrame { context->value(), opening, size.width().value(), size.height().value(), cut_child });
            continue;
        }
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
    FrameResources resources;
    Compositing::RustFFI::CanvasAtStart start { Gfx::FloatMatrix4x4::identity(), surface.rect(), false };
    {
        Compositor::SkiaPainter painter { surface, start, resources, {} };
        auto callbacks = painter.raster_painter();
        if (!lb_local_raster_frame(document.layout_node_arena().host(), read, &callbacks, whole_document, frames.span(), &resources, add_font, add_frame))
            return false;
    }
    surface.flush_and_submit();
    return true;
}

bool rasterize_at(Web::DOM::Document& document, uint8_t* output, int width, int height, bool whole_document, [[maybe_unused]] lb_layer* layer)
{
    auto bitmap = Gfx::Bitmap::create(Gfx::BitmapFormat::BGRA8888,
        Gfx::AlphaType::Premultiplied, { width, height });
    if (bitmap.is_error())
        return false;

    auto surface = Gfx::PaintingSurface::wrap_bitmap(*bitmap.value());
    ChildBudget budget;
#ifdef LB_MANUAL_TICK
    if (layer) {
        surface->canvas().clear(SK_ColorWHITE);
        Opening opening { *layer, *surface, SK_ColorBLACK };
        if (!paint(document, *surface, whole_document, budget, &opening) || opening.invalid)
            return false;
    } else
#endif
    if (!paint(document, *surface, whole_document, budget))
        return false;
    auto* pixel = output;
    for (int y = 0; y < height; ++y) {
        for (int x = 0; x < width; ++x) {
            auto color = bitmap.value()->get_pixel(x, y);
            *pixel++ = color.red();
            *pixel++ = color.green();
            *pixel++ = color.blue();
            *pixel++ = color.alpha();
        }
    }
#ifdef LB_MANUAL_TICK
    if (layer && layer->visible) {
        // Skia paints the child into a temporary layer. Clearing it would
        // expose the parent's background. For source-over, white minus
        // black is the transmitted fraction and black is premultiplied RGB.
        auto other = *layer;
        other.visible = 0;
        Opening opening { other, *surface, SK_ColorWHITE };
        surface->canvas().clear(SK_ColorWHITE);
        ChildBudget second;
        if (!paint(document, *surface, whole_document, second, &opening) || opening.invalid
            || !other.visible || other.left != layer->left || other.top != layer->top)
            return false;
        for (int y = 0; y < height; ++y) {
            for (int x = 0; x < width; ++x, output += 4) {
                auto white = bitmap.value()->get_pixel(x, y);
                int transmitted = white.red() - output[0];
                if (white.alpha() != 255 || output[3] != 255 || transmitted < 0
                    || white.green() - output[1] != transmitted || white.blue() - output[2] != transmitted)
                    return false;
                output[3] = 255 - transmitted;
            }
        }
    }
#endif
    return true;
}
