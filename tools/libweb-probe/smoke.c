#include "probe.h"
#include <math.h>
#include <stdio.h>
#include <string.h>

#define CHECK(test) do { if (!(test)) { fprintf(stderr, "failed line %d: %s\n", __LINE__, #test); return 1; } } while (0)
#define INPUT(s) ((const uint8_t*)(s)), (sizeof(s) - 1)

int main(void)
{
    static const char html[] = "<!doctype html><div id=x style='width:27px'>start</div>";
    uint8_t result[512];
    size_t n = 0;
    CHECK(!lb_open(INPUT(html)));
    CHECK(lb_initialize() == 0);
    CHECK(lb_initialize() == 1);
#ifdef LB_REQUESTS
    CHECK(lb_address(INPUT("about:blank")) == 0);
    CHECK(lb_address(INPUT("about:blank")) == 1);
#endif
    CHECK(!lb_open(INPUT("\xff")));
    struct lb_page* page = lb_open(INPUT(html));
    CHECK(page);
    CHECK(!lb_open(INPUT(html)));
    CHECK(lb_eval(page, INPUT("document.URL"), result, sizeof(result), &n) == 0);
    CHECK(n == 11 && !memcmp(result, "about:blank", n));
    static const char expected[] = "<!DOCTYPE html><html><head></head><body>"
        "<div id=\"x\" style=\"width:27px\">start</div></body></html>";
    CHECK(lb_serialize(page, result, sizeof(result), &n) == 0);
    CHECK(n == sizeof(expected) - 1 && !memcmp(result, expected, n));
    CHECK(lb_eval(page, INPUT("let saved=document.getElementById('x'); saved.textContent='live'; "
        "String(saved.offsetWidth)"), result, sizeof(result), &n) == 0);
    printf("width=%.*s\n", (int)n, result);
    CHECK(n == 2 && !memcmp(result, "27", n));
    CHECK(lb_eval(page, INPUT("saved.style.width='43px'; "
        "String(saved===document.querySelector('#x'))+':'+saved.textContent+':'+saved.offsetWidth"),
        result, sizeof(result), &n) == 0);
    printf("identity:text:width=%.*s\n", (int)n, result);
    CHECK(n == 12 && !memcmp(result, "true:live:43", n));
    CHECK(lb_eval(page, INPUT("42"), result, sizeof(result), &n) == 2 && n == 0);
    CHECK(lb_eval(page, INPUT("\xff"), result, sizeof(result), &n) == 1 && n == 0);
    result[0] = 7;
    CHECK(lb_eval(page, INPUT("'abc'"), result, 2, &n) == 3 && n == 3 && result[0] == 7);
    CHECK(lb_serialize(page, result, sizeof(result) - 1, &n) == 0);
    result[n] = 0;
    printf("html=%s\n", result);
    CHECK(!strncmp((const char*)result, "<!DOCTYPE html>", 15));
    CHECK(strstr((const char*)result, ">live</div>"));
    CHECK(lb_eval(page, INPUT("saved.style.cssText='position:absolute;top:30px;left:40px;width:80px;height:50px';"
        "let log=[]; for (let type of ['mousemove','mousedown','mouseup','click']) {"
        "document.addEventListener(type,e=>{"
        "log.push([e.type,e.target===saved,e.isTrusted,e.clientX,e.clientY,e.buttons,e.detail].join(':'));"
        "if(e.type==='mousedown')e.preventDefault();"
        "}); } 'ready'"), result, sizeof(result), &n) == 0);
    CHECK(lb_mouse(NULL, 50, 40, LB_MOUSE_MOVE, 0, NULL) == 1);
    CHECK(lb_mouse(page, NAN, 40, LB_MOUSE_MOVE, 0, NULL) == 1);
    CHECK(lb_mouse(page, 50, INFINITY, LB_MOUSE_MOVE, 0, NULL) == 1);
    CHECK(lb_mouse(page, -0.1, 40, LB_MOUSE_MOVE, 0, NULL) == 1);
    CHECK(lb_mouse(page, LB_WIDTH, 40, LB_MOUSE_MOVE, 0, NULL) == 1);
    CHECK(lb_mouse(page, 50, LB_HEIGHT, LB_MOUSE_MOVE, 0, NULL) == 1);
    CHECK(lb_mouse(page, 50, 40, 3, 0, NULL) == 1);
    CHECK(lb_mouse(page, 50, 40, LB_MOUSE_MOVE, 1, NULL) == 1);
    CHECK(lb_mouse(page, 50, 40, LB_MOUSE_PRESS, 0, NULL) == 1);
    CHECK(lb_mouse(page, 50, 40, LB_MOUSE_PRESS, 256, NULL) == 1);
    CHECK(lb_mouse(page, 50, 40, LB_MOUSE_RELEASE, 1, NULL) == 1);
    CHECK(lb_mouse(page, 50.75, 40.25, LB_MOUSE_MOVE, 0, NULL) == 0);
    CHECK(lb_mouse(page, 50, 40, LB_MOUSE_PRESS, 1, NULL) == 0);
    CHECK(lb_mouse(page, 50, 40, LB_MOUSE_PRESS, 1, NULL) == 1);
    CHECK(lb_mouse(page, 51, 41, LB_MOUSE_MOVE, 0, NULL) == 0);
    CHECK(lb_mouse(page, 51, 41, LB_MOUSE_RELEASE, 256, NULL) == 1);
    CHECK(lb_mouse(page, 51, 41, LB_MOUSE_RELEASE, 0, NULL) == 0);
    CHECK(lb_mouse(page, 120, 40, LB_MOUSE_PRESS, 1, NULL) == 0);
    CHECK(lb_mouse(page, 120, 40, LB_MOUSE_RELEASE, 1, NULL) == 0);
    CHECK(lb_eval(page, INPUT("log.join('|')"), result, sizeof(result), &n) == 0);
    printf("mouse=%.*s\n", (int)n, result);
    static const char events[] = "mousemove:true:true:50:40:0:0|mousedown:true:true:50:40:1:1|"
        "mousemove:true:true:51:41:1:0|mouseup:true:true:51:41:0:1|click:true:true:51:41:0:1|"
        "mousedown:false:true:120:40:1:1|mouseup:false:true:120:40:0:1|click:false:true:120:40:0:1";
    CHECK(n == sizeof(events) - 1 && !memcmp(result, events, n));
    lb_close(page);
    CHECK(lb_mouse(page, 50, 40, LB_MOUSE_MOVE, 0, NULL) == 1);
    CHECK(lb_eval(page, INPUT("'stale'"), result, sizeof(result), &n) == 1);
    puts("PASS");
    return 0;
}
