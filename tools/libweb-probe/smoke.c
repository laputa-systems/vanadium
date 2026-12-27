#include "probe.h"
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
    CHECK(!lb_open(INPUT("\xff")));
    struct lb_page* page = lb_open(INPUT(html));
    CHECK(page);
    CHECK(!lb_open(INPUT(html)));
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
    lb_close(page);
    CHECK(lb_eval(page, INPUT("'stale'"), result, sizeof(result), &n) == 1);
    puts("PASS");
    return 0;
}
