#include "probe.h"
#include <stdio.h>
#include <string.h>

#define CHECK(test) do { if (!(test)) { fprintf(stderr, "failed line %d: %s\n", __LINE__, #test); return 1; } } while (0)
#define INPUT(s) ((const uint8_t*)(s)), (sizeof(s) - 1)

static uint8_t pixels[LB_WIDTH * LB_HEIGHT * 4];

static int matches(size_t x, size_t y, uint8_t red, uint8_t green, uint8_t blue)
{
    const uint8_t* p = pixels + 4 * (y * LB_WIDTH + x);
    printf("(%zu,%zu) rgba=%u,%u,%u,%u\n", x, y, p[0], p[1], p[2], p[3]);
    return p[0] == red && p[1] == green && p[2] == blue && p[3] == 255;
}

static size_t white_pixels_in_box(void)
{
    size_t count = 0;
    for (size_t y = 0; y < 24; ++y) {
        for (size_t x = 0; x < 64; ++x) {
            const uint8_t* p = pixels + 4 * (y * LB_WIDTH + x);
            if (p[0] == 255 && p[1] == 255 && p[2] == 255 && p[3] == 255)
                ++count;
        }
    }
    return count;
}

int main(int argc, char** argv)
{
    static const char html[] = "<!doctype html><style>body{margin:0;background:#14283c}"
        "div{width:32px;height:24px;background:#c8280a}</style><div></div>";
    CHECK(argc == 1 || (argc == 2 && !strcmp(argv[1], "--text")));
    CHECK(lb_initialize() == 0);
    struct lb_page* page = lb_open(INPUT(html));
    CHECK(page);
    size_t n = 0;
    CHECK(lb_render(NULL, pixels, sizeof(pixels), &n) == 1 && n == 0);
    CHECK(lb_render(page, NULL, sizeof(pixels), &n) == 1 && n == 0);
    CHECK(lb_render(page, pixels, sizeof(pixels), NULL) == 1);
    memset(pixels, 17, sizeof(pixels));
    CHECK(lb_render(page, pixels, sizeof(pixels) - 1, &n) == 3 && n == sizeof(pixels));
    for (size_t i = 0; i < sizeof(pixels); ++i)
        CHECK(pixels[i] == 17);
    CHECK(lb_render(page, pixels, sizeof(pixels), &n) == 0 && n == sizeof(pixels));
    CHECK(matches(8, 9, 200, 40, 10));
    CHECK(matches(40, 9, 20, 40, 60));
    CHECK(matches(8, 32, 20, 40, 60));
    uint8_t result[16];
    CHECK(lb_eval(page, INPUT("let box=document.querySelector('div'); box.style.width='64px'; "
        "box.style.backgroundColor='#05acde'; String(box.offsetWidth)"), result, sizeof(result), &n) == 0);
    CHECK(n == 2 && !memcmp(result, "64", n));
    CHECK(lb_render(page, pixels, sizeof(pixels), &n) == 0 && n == sizeof(pixels));
    CHECK(matches(8, 9, 5, 172, 222));
    CHECK(matches(40, 9, 5, 172, 222));
    CHECK(matches(8, 32, 20, 40, 60));
    if (argc == 2) {
        CHECK(white_pixels_in_box() == 0);
        CHECK(lb_eval(page, INPUT("box.style.font='20px/24px SerenitySans'; box.style.color='white'; "
            "box.textContent='Hello'"), result, sizeof(result), &n) == 0);
        CHECK(n == 5 && !memcmp(result, "Hello", n));
        CHECK(lb_render(page, pixels, sizeof(pixels), &n) == 0 && n == sizeof(pixels));
        size_t ink = white_pixels_in_box();
        printf("white pixels in text=%zu\n", ink);
        CHECK(ink > 0 && ink < 64 * 24);
        CHECK(matches(8, 32, 20, 40, 60));
        CHECK(lb_eval(page, INPUT("box.textContent=''"), result, sizeof(result), &n) == 0 && n == 0);
        CHECK(lb_render(page, pixels, sizeof(pixels), &n) == 0 && n == sizeof(pixels));
        CHECK(white_pixels_in_box() == 0);
        CHECK(matches(8, 9, 5, 172, 222));
    }
    lb_close(page);
    CHECK(lb_render(page, pixels, sizeof(pixels), &n) == 1 && n == 0);
    puts("PASS");
    return 0;
}
