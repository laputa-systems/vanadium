#ifndef LIBWEB_PROBE_H
#define LIBWEB_PROBE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

struct lb_page;

// Trusted, self-contained UTF-8 fixtures only. One page per fresh process.
// Call once on the initial thread before handing any input to the probe.
int lb_initialize(void);
struct lb_page* lb_open(const uint8_t* html, size_t length);

// Runs once. On success copies exactly *written UTF-8 bytes without a terminator.
// 1 invalid input, 2 no string completion, 3 insufficient capacity (*written
// gives the required size). A short output buffer does not undo script effects.
int lb_eval(struct lb_page* page, const uint8_t* source, size_t length,
    uint8_t* output, size_t capacity, size_t* written);

// Same output contract as lb_eval. Serializes the live HTML document.
int lb_serialize(struct lb_page* page, uint8_t* output, size_t capacity, size_t* written);

// Scale-one viewport coordinates in [0, LB_WIDTH) x [0, LB_HEIGHT), floored
// to device pixels. Move takes count 0. Alternate primary presses (1..255)
// and releases (0..255). The press count determines release and click detail.
// 0 dispatched (including preventDefault), 1 invalid input, 2 dropped.
enum lb_mouse_action {
    LB_MOUSE_MOVE = 0,
    LB_MOUSE_PRESS = 1,
    LB_MOUSE_RELEASE = 2,
};
int lb_mouse(struct lb_page* page, double x, double y, unsigned action, unsigned click_count);

#define LB_WIDTH 800
#define LB_HEIGHT 600

// --pixels, --local-pixels and --local-page write a tightly packed, top-down,
// premultiplied RGBA8 viewport. 0 success, 1 invalid input, 2 raster
// failure, 3 insufficient capacity (*written gives the required size).
int lb_render(struct lb_page* page, uint8_t* output, size_t capacity, size_t* written);

// In --requests and --local-page, configure the freshly initialized
// document before lb_open. Spans are borrowed only for this call.
// The host supplies a validated navigator identity. Platform must equal
// the native platform. Accept one address, either about:blank or a
// canonical IPv4 loopback HTTP URL without credentials. Return 0 for
// success and 1 for unsupported values or an invalid lifecycle.
struct lb_span {
    const uint8_t* data;
    size_t length;
};
int lb_identity(struct lb_span agent, struct lb_span platform, const struct lb_span* languages, size_t count);
int lb_address(const uint8_t* address, size_t length);
// Same output contract as lb_serialize, using the live document title.
int lb_title(struct lb_page* page, uint8_t* output, size_t capacity, size_t* written);

// --requests or --local-page. Only a single same-origin GET /next is supported.
// Each host call pumps a bounded number of nonblocking event loop turns.
// 0 success, 1 invalid input or stale serial. Take returns serial and length
// zero if idle, or 3 with required length if the path buffer is too short.
// Check writes 0 after abort, 1 otherwise. Consume each taken serial once
// with response (HTTP 200..599, <=16 MiB UTF-8) or network error, even if
// aborted. 204, 205 and 304 require an empty body. A malformed response
// leaves the request available for retry.
int lb_take_request(struct lb_page*, uint64_t* serial, uint8_t* path, size_t capacity, size_t* written);
int lb_check_request(struct lb_page*, uint64_t serial, int* active);
int lb_response(struct lb_page*, uint64_t serial, unsigned status, const uint8_t* body, size_t length);
int lb_network_error(struct lb_page*, uint64_t serial);

// Pass NULL after a failed open. The window agent lives until process exit.
void lb_close(struct lb_page* page);

#ifdef __cplusplus
}
#endif

#endif
