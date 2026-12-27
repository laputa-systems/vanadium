#include "probe.h"
#include <stdio.h>
#include <string.h>

#define CHECK(test) do { if (!(test)) { fprintf(stderr, "failed line %d: %s\n", __LINE__, #test); return 1; } } while (0)
#define INPUT(s) ((const uint8_t*)(s)), (sizeof(s) - 1)

static bool inspect(void* state, const uint16_t* name, size_t length, const struct lb_field* field)
{
    unsigned* index = state;
    switch ((*index)++) {
    case 0: return !name && !length && field->kind == LB_OBJECT;
    case 1: return name && !length && field->kind == LB_NULL;
    case 2: return length == 1 && *name == 'b' && field->kind == LB_TRUE;
    case 3: return length == 1 && *name == 'n' && field->kind == LB_NUMBER && field->number == -1.5;
    case 4: return length == 1 && *name == 0xd800 && field->kind == LB_STRING
        && field->length == 2 && field->text[0] == 0x03c0 && field->text[1] == 0xdc00;
    default: return false;
    }
}

static bool stop(void* state, const uint16_t* name, size_t length, const struct lb_field* field)
{
    bool* observed = state;
    *observed = !name && !length && field->kind == LB_FALSE;
    return false;
}

static bool reject_child(void* context, const struct lb_node* node)
{
    unsigned* count = context;
    ++*count;
    return node->type == 9 && node->id == node->parent;
}

int main(void)
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_address(INPUT("http://127.0.0.1:8080/start")) == 0);
    struct lb_page* page = lb_open(INPUT("<!doctype html><script>let state = document.readyState, count = 0;"
        "document.addEventListener('DOMContentLoaded', () => state += document.readyState);"
        "window.addEventListener('load', () => state += document.readyState);</script>"));
    CHECK(page);
    uint64_t serial;
    uint8_t result[128];
    size_t size;
    CHECK(lb_take_request(page, &serial, result, sizeof(result), &size) == 0 && !serial);
    CHECK(lb_eval(page, INPUT("state"), result, sizeof(result), &size) == 0);
    CHECK(size == strlen("loadinginteractivecomplete") && !memcmp(result, "loadinginteractivecomplete", size));
    size_t allocated, used, nodes, listeners;
    CHECK(lb_heap(page, &used, &allocated) == 0 && used && used <= allocated);
    CHECK(lb_counters(page, &nodes, &listeners) == 0 && nodes >= 6 && listeners == 2);
    unsigned index = 0;
    CHECK(lb_snapshot(page, &index, reject_child) == 2 && index == 2);
    uint64_t tree, text, tree_after, text_after;
    CHECK(lb_versions(page, &tree, &text) == 0);
    CHECK(lb_eval(page, INPUT("document.body.id='one'"), result, sizeof(result), &size) == 0);
    CHECK(lb_versions(page, &tree_after, &text_after) == 0 && tree_after != tree);
    CHECK(lb_eval(page, INPUT("document.querySelector('script').firstChild.data='abc'"), result, sizeof(result), &size) == 0);
    CHECK(lb_versions(page, &tree, &text) == 0 && text_after != text);
    index = 0;
    CHECK(lb_inspect(page, INPUT("++count; ({'':null, b:true, n:-1.5, '\\ud800':'π\\udc00'})"), &index, inspect) == 0);
    CHECK(index == 5);
    index = 0;
    CHECK(lb_inspect(page, INPUT("({get a() { ++count; return 1 }})"), &index, inspect) == 2 && index == 1);
    index = 0;
    CHECK(lb_inspect(page, INPUT("new Proxy({}, {ownKeys() { ++count; return [] }})"), &index, inspect) == 2 && !index);
    CHECK(lb_inspect(page, INPUT("throw 'failure'"), &index, inspect) == 4 && !index);
    bool observed = false;
    CHECK(lb_inspect(page, INPUT("++count; false"), &observed, stop) == 2 && observed);
    CHECK(lb_eval(page, INPUT("String(count)"), result, sizeof(result), &size) == 0 && size == 1 && *result == '2');
    lb_close(page);
    puts("PASS navigation");
    return 0;
}
