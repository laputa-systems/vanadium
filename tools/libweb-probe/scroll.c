#include "probe.h"
#include <stdio.h>
#include <string.h>

#define CHECK(test) do { if (!(test)) { fprintf(stderr, "failed line %d: %s\n", __LINE__, #test); return 1; } } while (0)
#define INPUT(s) ((const uint8_t*)(s)), (sizeof(s) - 1)

static uint8_t viewport[800 * 600 * 4];
static uint8_t whole[785 * 1150 * 4];
static uint8_t again[sizeof(whole)];

struct target {
    uint32_t count;
    uint32_t index;
};

static bool locate(void* context, const struct lb_node* node)
{
    struct target* target = context;
    if (node->type != 2)
        ++target->count;
    else if (node->name.length == 2 && !memcmp(node->name.data, "id", 2)
        && node->value.length == 6 && !memcmp(node->value.data, "target", 6))
        target->index = target->count - 1;
    return true;
}

static bool one_box(void* context, double x, double y, double width, double height)
{
    struct lb_rect* box = context;
    if (box->width)
        return false;
    *box = (struct lb_rect) { x, y, width, height };
    return true;
}

struct lines {
    struct lb_rect boxes[4];
    size_t count;
};

static bool append_line(void* context, double x, double y, double width, double height)
{
    struct lines* lines = context;
    if (lines->count == 4)
        return false;
    lines->boxes[lines->count++] = (struct lb_rect) { x, y, width, height };
    return true;
}

static bool red(uint8_t* image, size_t width, size_t y)
{
    uint8_t* p = image + (y * width + 20) * 4;
    printf("y=%zu rgba=%u,%u,%u,%u\n", y, p[0], p[1], p[2], p[3]);
    return p[0] == 255 && !p[1] && !p[2] && p[3] == 255;
}

int main(void)
{
    setbuf(stdout, NULL);
    CHECK(lb_initialize() == 0);
    CHECK(lb_address(INPUT("http://127.0.0.1:8080/tall")) == 0);
    struct lb_page* page = lb_open(INPUT("<!doctype html><body style='margin:0'><div style='height:700px'></div>"
        "<div id=target style='width:100px;height:50px;background:red'></div><div style='height:400px'></div>"
        "<script>let clicks=0,wheels=0,box=document.getElementById('target');"
        "box.addEventListener('click',e=>{if(e.isTrusted)++clicks});"
        "window.addEventListener('wheel',e=>{if(e.isTrusted)++wheels})</script>"));
    CHECK(page);
    struct target target = { 0 };
    CHECK(lb_snapshot(page, &target, locate) == 0 && target.index > 0);
    uint16_t selector[] = { 'd', 'i', 'v', '#', 't', 'a', 'r', 'g', 'e', 't' };
    uint32_t selected;
    CHECK(lb_query(page, 0, selector, 10, &selected) == 0 && selected == target.index);
    CHECK(lb_query(page, selected, selector, 10, &selected) == 0 && selected == 0);
    CHECK(lb_query(page, 0, selector, 4, &selected) == 2);
    CHECK(lb_query(page, target.count, selector, 10, &selected) == 2);
    struct lb_metrics m;
    CHECK(lb_viewport(page, 800, 600, &m) == 0);
    CHECK(m.client_width == 785 && m.client_height == 600 && m.content_width == 785 && m.content_height == 1150);
    struct lb_rect rect;
    CHECK(lb_bounds(page, 0, &rect) == 1 && lb_bounds(page, target.count, &rect) == 2);
    CHECK(lb_bounds(page, target.index, &rect) == 0 && rect.y == 700 && rect.x == 0 && rect.width == 100 && rect.height == 50);
    size_t n;
    CHECK(lb_render(page, viewport, sizeof(viewport), &n) == 0 && n == sizeof(viewport) && !red(viewport, 800, 310));
    CHECK(lb_capture(page, 800, 1150, whole, sizeof(whole), &n) == 2);
    CHECK(lb_capture(page, 785, 1150, whole, sizeof(whole) - 1, &n) == 3 && n == sizeof(whole));
    CHECK(lb_capture(page, 785, 1150, whole, sizeof(whole), &n) == 0 && n == sizeof(whole) && red(whole, 785, 710));
    CHECK(lb_scroll(page, 500, 400) == 0);
    CHECK(lb_viewport(page, 800, 600, &m) == 0 && !m.x && m.y == 400);
    CHECK(lb_viewport(page, 1, 1, &m) == 2);
    CHECK(lb_viewport(page, 800, 600, &m) == 0 && !m.x && m.y == 400);
    CHECK(m.client_width == 785 && m.client_height == 600 && m.content_width == 785 && m.content_height == 1150);
    CHECK(lb_viewport(page, 800, 8, &m) == 0);
    CHECK(lb_viewport(page, 8, 600, &m) == 2);
    CHECK(lb_viewport(page, 800, 600, &m) == 0 && m.client_width == 785 && m.client_height == 600 && m.y == 400);
    CHECK(lb_bounds(page, target.index, &rect) == 0 && rect.y == 300);
    CHECK(lb_fragments(page, target.index, &rect, NULL) == 1);
    CHECK(lb_fragments(page, target.count, &rect, one_box) == 2);
    CHECK(lb_fragments(page, target.index, &rect, one_box) == 3);
    rect.width = 0;
    CHECK(lb_fragments(page, target.index, &rect, one_box) == 0);
    CHECK(rect.x == 0 && rect.y == 300 && rect.width == 100 && rect.height == 50);
    CHECK(lb_render(page, viewport, sizeof(viewport), &n) == 0 && red(viewport, 800, 310));
    CHECK(lb_capture(page, 785, 1150, again, sizeof(again), &n) == 0 && !memcmp(whole, again, sizeof(whole)));
    CHECK(lb_mouse(page, 20, 310, LB_MOUSE_PRESS, 1, NULL) == 0);
    CHECK(lb_mouse(page, 20, 310, LB_MOUSE_RELEASE, 1, NULL) == 0);
    CHECK(lb_wheel(page, 20, 310, 0, -400, NULL) == 0);
    CHECK(lb_viewport(page, 800, 600, &m) == 0 && !m.y);
    CHECK(lb_wheel(page, 20, 310, 0, 400, NULL) == 0);
    CHECK(lb_viewport(page, 800, 600, &m) == 0 && m.y == 400);
    uint8_t result[64];
    CHECK(lb_eval(page, INPUT("clicks+'|'+wheels+'|'+scrollY"), result, sizeof(result), &n) == 0);
    CHECK(n == 7 && !memcmp(result, "1|2|400", n));
    CHECK(lb_eval(page, INPUT("window.addEventListener('wheel',e=>e.preventDefault(),{passive:false});'set'"),
        result, sizeof(result), &n) == 0);
    CHECK(lb_wheel(page, 20, 310, 0, 90, NULL) == 0);
    CHECK(lb_viewport(page, 800, 600, &m) == 0 && m.y == 400);
    CHECK(lb_scroll(page, 0, UINT32_MAX) == 0);
    CHECK(lb_viewport(page, 800, 600, &m) == 0 && m.y == 550);
    CHECK(lb_scroll(page, 0, 0) == 0);
    CHECK(lb_eval(page, INPUT("box.style.cssText='position:absolute;left:10px;top:23px;width:20px;height:120px;"
        "font:20px/30px sans-serif;word-break:break-all';box.textContent='WWWW';'ok'"), result, sizeof(result), &n) == 0);
    CHECK(lb_viewport(page, 800, 600, &m) == 0 && !m.y);
    rect.width = 0;
    CHECK(lb_fragments(page, target.index, &rect, one_box) == 0);
    CHECK(rect.x == 10 && rect.y == 23 && rect.width == 20 && rect.height == 120);
    uint32_t text = target.index + 1;
    rect.width = 0;
    CHECK(lb_fragments(page, text, &rect, one_box) == 3);
    struct lines lines = { .count = 0 };
    CHECK(lb_fragments(page, text, &lines, append_line) == 0 && lines.count == 4);
    for (size_t i = 0; i < lines.count; ++i) {
        struct lb_rect line = lines.boxes[i];
        CHECK(line.x == 10 && line.width > 0 && line.width == lines.boxes[0].width && line.height == 20);
        CHECK(line.y == lines.boxes[0].y + (double)i * 30);
    }
    CHECK(lb_eval(page, INPUT("box.style.display='none';'ok'"), result, sizeof(result), &n) == 0);
    lines.count = 0;
    CHECK(lb_fragments(page, text, &lines, append_line) == 0 && !lines.count);
    CHECK(lb_fragments(page, target.index, &lines, append_line) == 0 && !lines.count);
    CHECK(lb_eval(page, INPUT("document.body.replaceChildren();'empty'"), result, sizeof(result), &n) == 0);
    CHECK(lb_viewport(page, 800, 600, &m) == 0 && m.client_width == 800 && m.client_height == 600);
    CHECK(lb_render(page, viewport, sizeof(viewport), &n) == 0 && n == sizeof(viewport));
    CHECK(lb_eval(page, INPUT("document.body.style.cssText='margin:0;width:8192px;height:1px';'wide'"), result, sizeof(result), &n) == 0);
    CHECK(lb_viewport(page, 800, 600, &m) == 0 && m.client_width == 800 && m.client_height == 585);
    CHECK(lb_scroll(page, 400, 0) == 0);
    CHECK(lb_viewport(page, 800, 600, &m) == 0 && m.x == 400);
    CHECK(lb_eval(page, INPUT("document.body.style.width='1px';'narrow'"), result, sizeof(result), &n) == 0);
    CHECK(lb_viewport(page, 800, 600, &m) == 0 && m.client_width == 800 && m.client_height == 600 && !m.x);
    CHECK(lb_render(page, again, sizeof(again), &n) == 0 && n == sizeof(viewport));
    CHECK(!memcmp(again, viewport, n));
    lb_close(page);
    puts("PASS scroll");
    return 0;
}
