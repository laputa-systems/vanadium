#include <Compositor/ConnectionFromWebContent.h>
#include <Compositor/SkiaBackendContext.h>
#include <LibCore/EventLoop.h>
#include <LibGfx/Bitmap.h>
#include <LibIPC/ChannelEnd.h>
#include <LibThreading/Thread.h>
#include <LibWeb/Compositor/CompositorConnection.h>
#include <LibWeb/DOM/Document.h>
#include <LibWeb/HTML/PaintConfig.h>
#include <LibWeb/Layout/NodeArena.h>
#include <LibWeb/Layout/RenderDocument.h>
#include "raster.h"

bool rasterize(Web::DOM::Document& document, uint8_t* output)
{
    Web::Layout::ForcedReadScope read { document };
    document.update_layout(Web::DOM::UpdateLayoutReason::RasterizeElement);
    if (!document.has_committed_viewport_box()
        || !document.record_display_list(read, {}, Web::Painting::PaintCommandCacheMode::ReadOnly))
        return false;
    auto bitmap = Gfx::Bitmap::create_shareable(Gfx::BitmapFormat::BGRA8888,
        Gfx::AlphaType::Premultiplied, { LB_WIDTH, LB_HEIGHT });
    if (bitmap.is_error())
        return false;

    auto pair = IPC::open_channel<Web::Compositor::CompositorConnection>();
    if (pair.is_error())
        return false;
    auto channel = pair.release_value();
    auto worker = Threading::Thread::construct("ProbeRaster"sv, [end = move(channel.peer_end)]() -> intptr_t {
        Core::EventLoop loop;
        auto state = Compositor::CompositorState::create(nullptr);
        auto peer = end.connect<Compositor::ConnectionFromWebContent>(state, 1);
        if (peer.is_error())
            return 1;
        peer.value()->set_on_death([&](auto&) { loop.quit(0); });
        return loop.exec();
    });
    worker->set_stack_size(8 << 20);
    if (worker->try_start().is_error())
        return false;

    // Rasterization is asynchronous. Wait for the following message on the
    // same channel, then shut down and join before sampling shared memory.
    auto& client = *channel.connection;
    bool submitted = client.rasterize_last_recording(*document.layout_node_arena().host(), read, bitmap.value());
    bool complete = submitted && !client.try_synchronize_for_testing().is_error();
    client.shutdown();
    auto joined = worker->join<void*>();
    if (!complete || joined.is_error() || joined.value() != nullptr)
        return false;
    for (int y = 0; y < LB_HEIGHT; ++y) {
        for (int x = 0; x < LB_WIDTH; ++x) {
            auto color = bitmap.value()->get_pixel(x, y);
            *output++ = color.red();
            *output++ = color.green();
            *output++ = color.blue();
            *output++ = color.alpha();
        }
    }
    return true;
}
