#ifdef LB_MANUAL_TICK
#    define _POSIX_C_SOURCE 200809L
#    include <time.h>
#endif
#include "probe.h"
#include <stdio.h>
#include <string.h>

#define CHECK(test) do { if (!(test)) { fprintf(stderr, "failed line %d: %s\n", __LINE__, #test); return 1; } } while (0)
#define INPUT(s) ((const uint8_t*)(s)), (sizeof(s) - 1)
#define EVAL(source, expected) do { \
    CHECK(lb_eval(page, INPUT(source), result, sizeof(result), &n) == 0); \
    printf("eval=%.*s\n", (int)n, result); \
    CHECK(n == sizeof(expected) - 1 && !memcmp(result, expected, n)); \
} while (0)

int main(void)
{
    uint8_t result[512];
    size_t n;
    uint64_t id, other;
    int active;
    setbuf(stdout, NULL);
    CHECK(lb_initialize() == 0);
    puts("initialized");
    struct lb_span agent = { INPUT("Browser/1") };
    struct lb_span platform = { INPUT("Linux x86_64") };
    struct lb_span languages[] = { { INPUT("fr-CA") }, { INPUT("en") } };
    CHECK(lb_identity(agent, platform, languages, 0) == 1);
    CHECK(lb_identity(agent, agent, languages, 2) == 1);
    CHECK(lb_identity(agent, platform, languages, 2) == 0);
    CHECK(lb_address(INPUT("https://127.0.0.1:8000/")) == 1);
    CHECK(lb_address(INPUT("http://127.0.0.1@example.org/")) == 1);
    CHECK(lb_address(INPUT("http://user@127.0.0.1/")) == 1);
    CHECK(lb_address(INPUT("http://127.1:8000/")) == 1);
    CHECK(lb_address(INPUT("http://127.0.0.1:8000/menu")) == 0);
    CHECK(lb_address(INPUT("http://127.0.0.1:8000/")) == 1);
    struct lb_page* page = lb_open(INPUT("<!doctype html><title>Initial</title><div id=x>start</div>"));
    CHECK(page);
    CHECK(lb_identity(agent, platform, languages, 2) == 1);
    CHECK(lb_title(page, result, sizeof(result), &n) == 0 && n == 7 && !memcmp(result, "Initial", n));
    EVAL("document.title='updated π'", "updated π");
    CHECK(lb_title(page, result, 3, &n) == 3 && n == 10);
    CHECK(lb_title(page, result, sizeof(result), &n) == 0 && n == 10 && !memcmp(result, "updated π", n));
    EVAL("location.origin + ':' + document.URL", "http://127.0.0.1:8000:http://127.0.0.1:8000/menu");
    EVAL("navigator.userAgent + ':' + navigator.platform + ':' + navigator.languages.join(',')",
        "Browser/1:Linux x86_64:fr-CA,en");
    EVAL("let target=document.getElementById('x'); let xhr;"
        "function send(path) { xhr=new XMLHttpRequest();"
        "xhr.onload=()=>{target.textContent=xhr.status+':'+xhr.responseText;"
        "queueMicrotask(()=>target.dataset.loaded=xhr.status)};"
        "xhr.onerror=()=>{target.textContent='error:'+xhr.status};"
        "xhr.onabort=()=>{target.textContent='aborted'};"
        "xhr.open('GET',path); xhr.send(); return target.textContent }"
        "send('/next')", "start");
    CHECK(lb_take_request(page, &id, result, 4, &n) == 3 && n == 5 && !id);
    CHECK(lb_take_request(page, &id, result, sizeof(result), &n) == 0 && id && n == 5 && !memcmp(result, "/next", n));
    printf("taken=%.*s\n", (int)n, result);
    CHECK(lb_take_request(page, &other, result, sizeof(result), &n) == 0 && !other && !n);
    CHECK(lb_check_request(page, id, &active) == 0 && active);
    CHECK(lb_network_error(page, id + 1) == 1);
    CHECK(lb_response(page, 0, 200, INPUT("wrong")) == 1);
    CHECK(lb_response(page, id, 199, INPUT("wrong")) == 1);
    CHECK(lb_response(page, id, 204, INPUT("wrong")) == 1);
    CHECK(lb_response(page, id, 600, INPUT("wrong")) == 1);
    CHECK(lb_response(page, id, 200, NULL, 1) == 1);
    CHECK(lb_response(page, id, 200, result, (16u << 20) + 1) == 1);
    CHECK(lb_response(page, id, 200, INPUT("\xed\xa0\x80")) == 1);
    EVAL("target.textContent+':'+xhr.readyState", "start:1");
    CHECK(lb_response(page, id, 200, INPUT("live π")) == 0);
    CHECK(lb_network_error(page, id) == 1);
    CHECK(lb_response(page, id, 200, INPUT("duplicate")) == 1);
    EVAL("target.textContent+':'+xhr.readyState+':'+target.dataset.loaded", "200:live π:4:200");
    CHECK(lb_serialize(page, result, sizeof(result), &n) == 0 && n < sizeof(result));
    result[n] = 0;
    CHECK(strstr((char*)result, ">200:live π</div>"));
    EVAL("send('/next')", "200:live π");
    CHECK(lb_take_request(page, &other, result, sizeof(result), &n) == 0 && other > id);
    CHECK(lb_network_error(page, other) == 0);
    EVAL("target.textContent", "error:0");
    EVAL("send('/next')", "error:0");
    CHECK(lb_take_request(page, &id, result, sizeof(result), &n) == 0 && id > other);
    EVAL("xhr.abort(); target.textContent", "aborted");
#ifdef LB_MANUAL_TICK
    uint32_t delay = 0;
    CHECK(lb_next_wake(page, &delay) == 0 && delay == 1);
#endif
    CHECK(lb_check_request(page, id, &active) == 0 && !active);
    CHECK(lb_response(page, id, 200, INPUT("late")) == 0);
    CHECK(lb_check_request(page, id, &active) == 1);
    EVAL("send('/denied')", "aborted");
    CHECK(lb_take_request(page, &id, result, sizeof(result), &n) == 0 && !id);
    EVAL("target.textContent", "error:0");
    EVAL("target.textContent='pending'; send('/next?other')", "pending");
    CHECK(lb_take_request(page, &id, result, sizeof(result), &n) == 0 && !id);
    EVAL("target.textContent", "error:0");
    EVAL("target.textContent='pending'; send('http://user@127.0.0.1:8000/next')", "pending");
    CHECK(lb_take_request(page, &id, result, sizeof(result), &n) == 0 && !id);
    EVAL("target.textContent", "error:0");
    EVAL("target.textContent='pending'; send('http://127.0.0.1:8001/next')", "pending");
    CHECK(lb_take_request(page, &id, result, sizeof(result), &n) == 0 && !id);
    EVAL("target.textContent", "error:0");
    EVAL("send('/next')", "error:0");
    CHECK(lb_take_request(page, &id, result, sizeof(result), &n) == 0 && id);
    CHECK(lb_response(page, id, 404, NULL, 0) == 0);
    EVAL("target.textContent", "404:");
    EVAL("send('/stock?item=coffee')", "404:");
    CHECK(lb_take_request(page, &id, result, sizeof(result), &n) == 0 && id);
    CHECK(n == strlen("/stock?item=coffee") && !memcmp(result, "/stock?item=coffee", n));
    CHECK(lb_network_error(page, id) == 0);
#ifdef LB_MANUAL_TICK
    CHECK(lb_next_wake(page, NULL) == 1);
    EVAL("let frames=0; requestAnimationFrame(()=>++frames); String(frames)", "0");
    CHECK(lb_next_wake(page, &delay) == 0 && delay > 0 && delay <= 17);
    for (unsigned i = 0; i < 24 && delay && delay <= 50; ++i) {
        struct timespec pause = { .tv_nsec = delay * 1000000L };
        CHECK(nanosleep(&pause, NULL) == 0);
        CHECK(lb_take_request(page, &id, result, sizeof(result), &n) == 0 && !id && !n);
        CHECK(lb_next_wake(page, &delay) == 0);
    }
    EVAL("String(frames)", "1");
    CHECK(!delay || delay > 50);
    EVAL("const later=setTimeout(()=>++frames,400); 'later'", "later");
    CHECK(lb_next_wake(page, &delay) == 0 && delay > 50 && delay <= 400);
    EVAL("const alarm=setTimeout(()=>++frames,30); 'armed'", "armed");
    CHECK(lb_next_wake(page, &delay) == 0 && delay && delay <= 30);
    EVAL("clearTimeout(alarm); 'cleared'", "cleared");
    CHECK(lb_take_request(page, &id, result, sizeof(result), &n) == 0 && !id);
    CHECK(lb_next_wake(page, &delay) == 0 && delay > 50 && delay <= 400);
    EVAL("clearTimeout(later); String(frames)", "1");
    CHECK(lb_next_wake(page, &delay) == 0 && (!delay || delay > 400));
#endif
    lb_close(page);
#ifdef LB_MANUAL_TICK
    CHECK(lb_next_wake(page, &delay) == 1);
#endif
    puts("PASS");
    return 0;
}
