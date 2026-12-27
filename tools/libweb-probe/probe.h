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

// Available in the --pixels build. Writes a tightly packed, top-down,
// premultiplied RGBA8 viewport. 0 success, 1 invalid input, 2 raster
// failure, 3 insufficient capacity (*written gives the required size).
int lb_render(struct lb_page* page, uint8_t* output, size_t capacity, size_t* written);

// Pass NULL after a failed open. The window agent lives until process exit.
void lb_close(struct lb_page* page);

#ifdef __cplusplus
}
#endif

#endif
