#pragma once

#include "probe.h"

#ifdef LB_MANUAL_TICK
#    include <AK/ByteBuffer.h>
#    include <AK/String.h>
#    include <LibURL/Forward.h>
#endif

namespace Web::DOM {
class Document;
}

void install_requests();
#ifdef LB_MANUAL_TICK
namespace Web {
class Page;
}
void install_dedicated_page(Web::Page&);
extern "C" void lb_fire_expired_timers();
uint32_t dedicated_wake_delay();
bool installed_origin(URL::URL const&);
void allow_worker_requests(URL::URL const&, Optional<String> entry = {});
#endif
void pump_requests(bool loading = false);
void finish_parser_requests();
enum class AddressSource { Fixture, Https, RelayedHttp };
bool set_address(Web::DOM::Document&, const uint8_t*, size_t, AddressSource);
bool is_open_page(lb_page*);
Web::DOM::Document* open_document(lb_page*);
void clear_requests();
#ifdef LB_MANUAL_TICK
bool fetch_child_html(URL::URL const&, ByteBuffer&, uint32_t&);
size_t pending_request_count();
bool& frame_requested(Web::DOM::Document&);
bool missing_image();
struct CanvasCallbacks {
    lb_blank_pixels blank;
    lb_encode_canvas encode_jpeg;
    lb_encode_canvas encode_webp;
};
CanvasCallbacks const& canvas_callbacks();
// The bindings take ownership of the returned Gfx::DecodedImageFrame.
extern "C" void* lb_local_image(uint8_t const*, size_t);
#endif
