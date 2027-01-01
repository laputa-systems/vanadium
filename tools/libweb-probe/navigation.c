#include "probe.h"
#include <stdio.h>
#include <stdlib.h>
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

static bool inspect_array(void* state, const uint16_t* name, size_t length, const struct lb_field* field)
{
    unsigned* index = state;
    switch ((*index)++) {
    case 0: return !name && !length && field->kind == LB_ARRAY;
    case 1: return name && !length && field->kind == LB_TRUE;
    case 2: return name && !length && field->kind == LB_NUMBER && field->number == -1.5;
    default: return name && !length && field->kind == LB_NULL;
    }
}

static bool nested(void* state, const uint16_t* name, size_t length, const struct lb_field* field)
{
    unsigned* index = state;
    switch ((*index)++) {
    case 0: return !name && field->kind == LB_OBJECT;
    case 1: return length == 1 && *name == 'a' && field->kind == LB_ARRAY;
    case 2: return name && !length && field->kind == LB_OBJECT;
    case 3: return length == 1 && *name == 'b' && field->kind == LB_TRUE;
    case 4:
    case 5: return name && !length && field->kind == LB_END;
    case 6: return length == 1 && *name == 'c' && field->kind == LB_NULL;
    default: return false;
    }
}

static bool count_fields(void* state, const uint16_t* name, size_t length, const struct lb_field* field)
{
    unsigned* count = state;
    if (!field || (!name) != (*count == 0) || (!name && length))
        return false;
    ++*count;
    return true;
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

static bool deny;
static int32_t service(const struct lb_service_request* request, void* context, lb_text emit)
{
    if (deny)
        return -2;
    if (request->session_storage == 1) {
        const uint16_t name[] = { 'q' };
        if (request->operation == LB_LENGTH) return 1;
        if (request->operation == LB_KEY && !request->index) return emit(context, name, 1) ? 0 : -5;
        if (request->operation == LB_GET && request->key_length == 1 && *request->key == 'q')
            return emit(context, name, 1) ? 0 : -5;
        return -1;
    }
    const uint16_t value[] = { 0xd800 };
    switch (request->operation) {
    case LB_READ_COOKIE: {
        const uint16_t line[] = { 'a', '=', '1' };
        return emit(context, line, 3) && !emit(context, line, 3) ? 0 : -5;
    }
    case LB_LENGTH: return 1;
    case LB_KEY: return request->index ? -1 : emit(context, value, 1) ? 0 : -5;
    case LB_GET:
        return request->key_length == 1 && *request->key == *value ? (emit(context, value, 1) ? 0 : -5) : -1;
    case LB_SET:
        return request->key_length == 1 && !request->value_length ? -3 : -5;
    case LB_EXTENSION_GET: {
        const uint16_t json[] = { '4', '7' };
        return request->key_length == 1 && *request->key == 'X' ? (emit(context, json, 2) ? 0 : -5) : -1;
    }
    case LB_EXTENSION_SET: {
        const uint16_t expected[] = { '{', '"', 'X', '"', ':', '4', '7', ',', '"', 'Y', '"', ':', '0', '}' };
        return !request->key_length && request->value_length == sizeof(expected) / sizeof(*expected)
            && !memcmp(request->value, expected, sizeof(expected)) ? 0 : -5;
    }
    case LB_QUERY_ACTIVE_TAB: {
        const uint16_t json[] = { '[', ']' };
        return !request->index && !request->key_length && !request->value_length && emit(context, json, 2) ? 0 : -5;
    }
    case LB_OPEN_EXTENSION_OPTIONS:
        return !request->index && !request->key_length && !request->value_length ? 0 : -5;
    case LB_WRITE_COOKIE: return -4;
    default: return -5;
    }
}

static unsigned resources;
static unsigned versioned_assets;
static uint32_t fetch(uint32_t kind, const uint8_t* path, size_t size, void* context, lb_resource_sink emit)
{
    static const char style[] = "/style.css?v=a%2Fb&v=x+y";
    static const char script[] = "/app.js?build";
    if (kind == LB_STYLE && size == sizeof(style) - 1 && !memcmp(path, style, size)) {
        ++versioned_assets;
        return emit(context, INPUT("#sheet{height:23px}")) ? 4 : 0;
    }
    if (kind == LB_CLASSIC_SCRIPT && size == sizeof(script) - 1 && !memcmp(path, script, size)) {
        ++versioned_assets;
        return emit(context, INPUT("let resourceHeight = document.getElementById('sheet').offsetHeight;")) ? 5 : 0;
    }
    if (!resources && kind == LB_STYLE && size == 9 && !memcmp(path, "/test.css", size)) {
        ++resources;
        return emit(context, INPUT("#sheet{width:31px}")) ? resources : 0;
    }
    if (resources == 1 && kind == LB_CLASSIC_SCRIPT && size == 8 && !memcmp(path, "/test.js", size)) {
        ++resources;
        return emit(context, INPUT("let resourceWidth = document.getElementById('sheet').offsetWidth;")) ? resources : 0;
    }
    static const char query[] = "/child?k=a%2Fb&k=x+y";
    if (resources == 2 && kind == LB_CHILD_DOCUMENT && size == sizeof(query) - 1 && !memcmp(path, query, size)) {
        ++resources;
        return emit(context, INPUT("<!doctype html><body>child response")) ? resources : 0;
    }
    return 0;
}

#ifdef LB_MANUAL_TICK
static unsigned font_requests;
static bool unexpected_font;
static uint32_t refuse_font(uint32_t kind, const uint8_t* path, size_t size, void* context, lb_resource_sink emit)
{
    (void)context;
    (void)emit;
    static const char reference[] = "/face.ttf?v=a%2Fb";
    ++font_requests;
    unexpected_font = kind != LB_FONT || size != sizeof(reference) - 1 || memcmp(path, reference, size);
    return 0;
}

static int font_document(void)
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_install_resources(refuse_font));
    CHECK(lb_address(INPUT("http://127.0.0.1:8080/start")) == 0);
    struct lb_page* page = lb_open(INPUT("<!doctype html><style>"
        "@font-face{font-family:Face;src:url(http://127.0.0.1:8081/other.ttf),url(/face.ttf?v=a%2Fb)}"
        "body{font-family:Face}</style><body>text<script>document.body.offsetWidth</script>"));
    CHECK(page && font_requests == 1 && !unexpected_font);
    uint8_t result[16];
    size_t size;
    CHECK(lb_eval(page, INPUT("Array.from(document.fonts)[0].status"), result, sizeof(result), &size) == 0);
    CHECK(size == 5 && !memcmp(result, "error", size));
    lb_close(page);
    return 0;
}
#endif

static int incomplete_document(bool frame)
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_address(INPUT("http://127.0.0.1:8080/start")) == 0);
    struct lb_page* page = frame
        ? lb_open(INPUT("<!doctype html><title>open</title><iframe sandbox srcdoc='example'></iframe>"))
        : lb_open(INPUT("<!doctype html><title>open</title><style>body{background:url(/unavailable.png)}</style><p>live</p>"));
    CHECK(page);
    static uint8_t result[LB_WIDTH * LB_HEIGHT * 4];
    size_t size;
    for (unsigned attempt = 0; attempt < 2; ++attempt) {
        size = 1;
        CHECK(lb_serialize(page, result, sizeof(result), &size) == (frame ? 2 : 0));
        CHECK(frame ? !size : size > 0);
        size = 1;
        CHECK(lb_render(page, result, sizeof(result), &size) == 2 && !size);
#ifdef LB_MANUAL_TICK
        CHECK(lb_present(page, LB_WIDTH, LB_HEIGHT, NULL, result, sizeof(result) - 1) == 1);
        CHECK(lb_present(page, LB_HEIGHT, LB_WIDTH, NULL, result, sizeof(result)) == 1);
        CHECK(lb_present(page, LB_WIDTH, LB_HEIGHT, NULL, result, sizeof(result)) == (frame ? 2 : 0));
        CHECK(lb_render(page, result, sizeof(result), &size) == 2 && !size);
#endif
        size = 1;
        CHECK(lb_capture(page, LB_WIDTH, LB_HEIGHT, result, sizeof(result), &size) == 2 && !size);
        if (!attempt) {
            CHECK(lb_eval(page, INPUT("document.querySelector('iframe,style').remove();"
                "document.querySelector('iframe,style') ? 'present' : document.title"), result, sizeof(result), &size) == 0);
            CHECK(size == 4 && !memcmp(result, "open", size));
        }
    }
    lb_close(page);
    CHECK(lb_title(page, result, sizeof(result), &size) == 1);
    puts(frame ? "PASS unsupported frame" : "PASS unavailable image");
    return 0;
}

static int document_scripts(void)
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_address(INPUT("http://127.0.0.1:8080/start")) == 0);
    const struct lb_preload malformed[] = {
        { { INPUT("var leaked = true") }, 0 }, { { INPUT("\xff") }, 0 },
    };
    CHECK(!lb_open_with_scripts(INPUT("empty"), NULL, 1));
    CHECK(!lb_open_with_scripts(INPUT("empty"), malformed, 2));
    struct lb_preload scripts[129] = {
        { { INPUT("var entry = navigation.currentEntry;"
            "var firstURL = entry && entry.index === 0 && navigation.entries().length === 1"
            " && entry === navigation.entries()[0] && history.length === 1 && entry.url;"
            "var seen = document.documentElement ? 'wrong' : 'empty'; queueMicrotask(()=>seen+='M')") }, 0 },
        { { INPUT("seen += 'B'; throw 2") }, 0 },
        { { INPUT("") }, 0 },
        { { INPUT("seen += 'C'") }, 0 },
#ifdef LB_MANUAL_TICK
        { { INPUT("document.marker = 'a'; self.localValue = 'i'") }, 1 },
        { { INPUT("document.addEventListener('probe', () => document.body.id = [document.marker, localValue, typeof seen].join('/'))") }, 1 },
        { { INPUT("document.addEventListener('probe', () => document.body.className = [typeof document.marker, typeof localValue].join('/'))") }, 32 },
#endif
    };
#ifdef LB_MANUAL_TICK
    size_t first_empty = 7;
    scripts[5].world = 33;
    CHECK(!lb_open_with_scripts(INPUT("empty"), scripts, first_empty));
    scripts[5].world = 1;
#else
    size_t first_empty = 4;
#endif
    static uint8_t padding[(1u << 19) + 1];
    memset(padding, ' ', sizeof(padding));
    for (size_t i = first_empty; i < 129; ++i)
        scripts[i] = (struct lb_preload) { { INPUT("") }, 0 };
    CHECK(!lb_open_with_scripts(INPUT("empty"), scripts, 129));
    size_t available = sizeof(padding) - 1;
    for (size_t i = 0; i < first_empty; ++i)
        available -= scripts[i].source.length;
    scripts[first_empty] = (struct lb_preload) { { padding, available + 1 }, 0 };
    CHECK(!lb_open_with_scripts(INPUT("empty"), scripts, 128));
    scripts[first_empty].source.length = available;
    struct lb_page* page = lb_open_with_scripts(INPUT("<!doctype html><script>seen += 'P'</script>"), scripts, 128);
    CHECK(page);
    uint8_t url[96];
    size_t length;
    CHECK(lb_eval(page, INPUT("entry && firstURL === entry.url && entry === navigation.currentEntry && entry === navigation.entries()[0]"
        " && entry.index === 0 && navigation.entries().length === 1 && history.length === 1 && entry.url"),
        url, sizeof(url), &length) == 0);
    const char* expected = "http://127.0.0.1:8080/start";
    CHECK(length == strlen(expected) && !memcmp(url, expected, length));
    CHECK(lb_execute(page, (struct lb_span) { padding, sizeof(padding) }) == 1);
    CHECK(lb_execute(page, (struct lb_span) { padding, sizeof(padding) - 1 }) == 0);
    CHECK(lb_execute(page, (struct lb_span) { INPUT("seen += 'A'; throw 3") }) == 2);
    CHECK(lb_execute(page, (struct lb_span) { INPUT("seen += 'D'; ({toString(){ seen += 'bad' }})") }) == 0);
    CHECK(lb_execute(page, (struct lb_span) { INPUT("\xff") }) == 1);
    uint8_t result[32];
    size_t n;
    CHECK(lb_eval(page, INPUT("typeof leaked === 'undefined' ? seen : 'leak'"), result, sizeof(result), &n) == 0);
    CHECK(n == strlen("emptyMBCPAD") && !memcmp(result, "emptyMBCPAD", n));
#ifdef LB_MANUAL_TICK
    CHECK(lb_eval(page, INPUT("document.dispatchEvent(new Event('probe'));"
        "String(document.body.id === 'a/i/undefined' && document.body.className === 'undefined/undefined'"
        " && !document.marker && !self.localValue)"), result, sizeof(result), &n) == 0);
    CHECK(n == 4 && !memcmp(result, "true", 4));
    bool observed_world = false;
    CHECK(!lb_create_world(page, 0) && !lb_create_world(page, 33));
    CHECK(!lb_create_world(page, 1) && !lb_create_world(page, 32));
    CHECK(lb_inspect_world(page, 1, INPUT("false"), &observed_world, stop) == 1);
    CHECK(lb_inspect_world(page, 2, INPUT("false"), &observed_world, stop) == 1);
    CHECK(!observed_world && lb_create_world(page, 2) && !lb_create_world(page, 2));
    CHECK(lb_inspect_world(page, 2, INPUT("globalThis.value=9; Boolean(self.localValue || document.marker || self.seen)"),
        &observed_world, stop) == 2 && observed_world);
    observed_world = false;
    CHECK(lb_inspect_world(page, 2, INPUT("value !== 9"), &observed_world, stop) == 2 && observed_world);
    CHECK(lb_eval(page, INPUT("var link = document.createElement('a'), changes = [];"
        "addEventListener('hashchange', e => changes.push(e.newURL));"
        "link.href = '#review'; document.body.appendChild(link); link.click(); location.hash"),
        url, sizeof(url), &length) == 0);
    uint64_t serial;
    uint32_t destination;
    CHECK(lb_take_request(page, &destination, &serial, url, sizeof(url), &length) == 0 && !serial);
    CHECK(lb_eval(page, INPUT("[location.hash, history.length, navigation.entries().length,"
        "navigation.currentEntry.index, entry === navigation.currentEntry, changes.length,"
        "changes[0] === location.href, navigation.currentEntry.url === location.href].join('|')"),
        url, sizeof(url), &length) == 0);
    expected = "#review|2|2|1|false|1|true|true";
    CHECK(length == strlen(expected) && !memcmp(url, expected, length));
    uint32_t mode;
    expected = "http://127.0.0.1:8080/start#review";
    CHECK(!lb_take_navigation(page, &mode, url, sizeof(url), &length) && mode == LB_FRAGMENT_PUSH);
    CHECK(length == strlen(expected) && !memcmp(url, expected, length));
    CHECK(lb_traverse_fragment(page, INPUT("http://127.0.0.1:8080/wrong"), -1) == 1);
    CHECK(lb_traverse_fragment(page, INPUT("http://127.0.0.1:8080/start"), -2) == 1);
    CHECK(!lb_traverse_fragment(page, INPUT("http://127.0.0.1:8080/start"), -1));
    CHECK(lb_eval(page, INPUT("[location.hash,history.length,navigation.currentEntry.index,"
        "entry===navigation.currentEntry,changes.length].join('|')"), url, sizeof(url), &length) == 0);
    expected = "|2|0|true|2";
    CHECK(length == strlen(expected) && !memcmp(url, expected, length));
    CHECK(!lb_traverse_fragment(page, INPUT("http://127.0.0.1:8080/start#review"), 1));
    CHECK(!lb_take_navigation(page, &mode, url, sizeof(url), &length) && mode == LB_NAVIGATION_NONE && !length);
    CHECK(lb_eval(page, INPUT("navigation.addEventListener('navigate', e=>e.preventDefault(), { once:true });'registered'"),
        url, sizeof(url), &length) == 0);
    CHECK(lb_navigate_fragment(page, INPUT("http://127.0.0.1:8080/start#review")) == 2);
    CHECK(lb_eval(page, INPUT("history.replaceState(7, '', '#replace'); history.pushState(9, '', '#push');"
        "[location.hash, history.state, history.length, navigation.entries().length,"
        "navigation.currentEntry.index, changes.length].join('|')"), url, sizeof(url), &length) == 0);
    expected = "#push|9|3|3|2|3";
    CHECK(length == strlen(expected) && !memcmp(url, expected, length));
    static uint8_t pixels[LB_WIDTH * LB_HEIGHT * 4];
    CHECK(lb_eval(page, INPUT("window.kid = document.createElement('iframe'); document.body.appendChild(kid);"
        "String(!!kid.contentDocument.body)"), url, sizeof(url), &length) == 0);
    CHECK(length == 4 && !memcmp(url, "true", 4));
    CHECK(lb_serialize(page, pixels, sizeof(pixels), &length) == 0 && length > 0);
    CHECK(lb_eval(page, INPUT("kid.contentWindow.history.replaceState(17,'');"
        "[kid.contentWindow.history.state,history.length,navigation.entries().length,navigation.currentEntry.index].join('|')"),
        url, sizeof(url), &length) == 0);
    expected = "17|3|3|2";
    CHECK(length == strlen(expected) && !memcmp(url, expected, length));
    CHECK(lb_eval(page, INPUT("kid.contentDocument.open(); kid.remove(); 'removed'"), url, sizeof(url), &length) == 0);
    CHECK(lb_serialize(page, pixels, sizeof(pixels), &length) == 0 && length > 0);
    CHECK(lb_render(page, pixels, sizeof(pixels), &length) == 0 && length == sizeof(pixels));
    CHECK(lb_eval(page, INPUT("history.back(); 'requested'"), url, sizeof(url), &length) == 0);
    length = 1;
    CHECK(lb_serialize(page, url, sizeof(url), &length) == 2 && !length);
    length = 1;
    CHECK(lb_render(page, pixels, sizeof(pixels), &length) == 2 && !length);
    length = 1;
    CHECK(lb_capture(page, LB_WIDTH, LB_HEIGHT, pixels, sizeof(pixels), &length) == 2 && !length);
#endif
    lb_close(page);
    CHECK(lb_execute(page, scripts[0].source) == 1);
    puts("PASS document-start scripts");
    return 0;
}

struct expected_node {
    uint16_t kind;
    size_t parent;
    const char* name;
    const char* value;
};

static const struct expected_node tree[] = {
    {9, 0, "", ""},
    {10, 0, "", ""},
    {1, 0, "html", ""},
    {1, 2, "head", ""},
    {1, 2, "body", ""},
    {1, 4, "div", ""},
    {2, 5, "id", "box"},
    {2, 5, "style", "width: 7px;"},
    {3, 5, "", "A�Ω"},
    {8, 5, "", "note"},
    {1, 4, "svg", ""},
    {1, 10, "a", ""},
    {2, 11, "xlink:href", "#box"},
};

#define RECORDS (sizeof(tree) / sizeof(tree[0]))
struct traversal {
    int64_t ids[RECORDS];
    size_t index;
    size_t stop;
    bool repeat;
};

static bool same_text(struct lb_span text, const char* expected)
{
    return text.length == strlen(expected) && (!text.length || !memcmp(text.data, expected, text.length));
}

static bool visit_record(void* context, const struct lb_node* record)
{
    struct traversal* state = context;
    size_t i = state->index++;
    if (i >= RECORDS)
        return false;
    const struct expected_node* expected = &tree[i];
    if (record->type != expected->kind || !same_text(record->name, expected->name)
        || !same_text(record->value, expected->value)) {
        fprintf(stderr, "unexpected node %zu type %u\n", i, (unsigned)record->type);
        return false;
    }
    if (state->repeat && state->ids[i] != record->id)
        return false;
    state->ids[i] = record->id;
    if (record->parent != state->ids[expected->parent])
        return false;
    if (record->type == 2) {
        if (record->id != record->parent)
            return false;
    } else {
        for (size_t j = 0; j < i; ++j)
            if (state->ids[j] == record->id)
                return false;
    }
    return i != state->stop;
}

static int snapshot_document(void)
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_address(INPUT("http://127.0.0.1:8080/live")) == 0);
    struct lb_page* page = lb_open(INPUT("<!doctype html><div id=box>A<!--note--></div><svg><a xlink:href='#box'></a></svg>"));
    CHECK(page);
    CHECK(lb_resolve_node(page, 0, 0) == 1);
    CHECK(lb_resolve_node(page, UINT32_MAX, 11) == 2);
    CHECK(lb_resolve_node(page, 0, 11) == 0);
    CHECK(lb_resolve_node(page, 0, 11) == 6);
    CHECK(lb_release_object(page, 11));
    CHECK(!lb_release_object(page, 11));
    uint8_t result[64];
    size_t size;
    CHECK(lb_eval(page, INPUT("const box=document.querySelector('div');"
        "for(const node of [window, document, box])node.addEventListener('sample',()=>{});"
        "box.firstChild.data='A\\ud800Ω';box.style.width='7px';'ok'"), result, sizeof(result), &size) == 0);
    size_t nodes, listeners;
    CHECK(lb_counters(page, &nodes, &listeners) == 0 && nodes == 10 && listeners == 3);
    struct traversal state = { .stop = RECORDS };
    CHECK(lb_snapshot(page, &state, visit_record) == 0 && state.index == RECORDS);
    state.repeat = true;
    for (size_t stop = 0; stop <= RECORDS; ++stop) {
        state.index = 0;
        state.stop = stop;
        int status = lb_snapshot(page, &state, visit_record);
        if (stop == RECORDS)
            CHECK(!status && state.index == RECORDS);
        else
            CHECK(status == 2 && state.index == stop + 1);
    }
    lb_close(page);
    CHECK(lb_snapshot(page, &state, visit_record) == 1 && state.index == RECORDS);
    puts("PASS live document snapshot");
    return 0;
}

static int opaque_document(void)
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_address(INPUT("data:text/html,<title>Opaque</title>")) == 0);
    struct lb_page* page = lb_open(INPUT("<title>Opaque</title>"));
    CHECK(page);
    uint8_t result[128];
    size_t n;
    CHECK(lb_eval(page, INPUT("location.origin + '|' + document.URL"), result, sizeof(result), &n) == 0);
    const char* expected = "null|data:text/html,<title>Opaque</title>";
    CHECK(n == strlen(expected) && !memcmp(result, expected, n));
    CHECK(lb_eval(page, INPUT("String(navigation.currentEntry === null && navigation.entries().length === 0)"),
        result, sizeof(result), &n) == 0);
    CHECK(n == 4 && !memcmp(result, "true", n));
    lb_close(page);
    puts("PASS opaque document");
    return 0;
}

#ifdef LB_MANUAL_TICK
static unsigned extension_assets;
static unsigned extension_entries;
static unsigned extension_imports;
static uint32_t extension_asset(uint32_t kind, const uint8_t* path, size_t size, void* context, lb_resource_sink emit)
{
    ++extension_assets;
    if (kind == LB_CLASSIC_SCRIPT && size == 10 && !memcmp(path, "/module.js", size)) {
        ++extension_entries;
        return emit(context, INPUT("import { n } from './value.js'; globalThis.imported = n;")) ? extension_assets : 0;
    }
    if (kind == LB_CLASSIC_SCRIPT && size == 9 && !memcmp(path, "/value.js", size)) {
        ++extension_imports;
        return emit(context, INPUT("export const n = 29;")) ? extension_assets : 0;
    }
    return fetch(kind, path, size, context, emit);
}

static int external_message(void)
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_address(INPUT("http://localhost/menu")) == 0);
    const struct lb_preload external = {
        { INPUT("(storage, query, options, post, slot) => {"
                "if (storage || query || options || slot !== 0) throw Error('internal API');"
                "globalThis.order = () => post(slot, 7, 'abc');"
                "return (serial, text) => document.title = serial + ':' + text }") }, LB_EXTERNAL_WORLD
    };
    const struct lb_preload invalid[] = { { { INPUT("1") }, 0 }, external };
    CHECK(!lb_open_with_scripts(INPUT("<title>Tea</title>"), invalid, 2));
    struct lb_page* page = lb_open_with_scripts(INPUT("<title>Tea</title><script>order()</script>"), &external, 1);
    CHECK(page);
    uint8_t slot = 1, kind = 1;
    uint32_t serial = 0, tab = 1;
    uint8_t result[4096];
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 3 && !slot && !tab && !kind && serial == 7 && !memcmp(result, "abc", 3));
    struct lb_span reply = { INPUT("21") };
    CHECK(!lb_extension_reply(page, 1, 7, reply, LB_MESSAGE));
    CHECK(!lb_extension_reply(page, 0, 7, reply, LB_BROADCAST));
    CHECK(!lb_extension_reply(page, 0, 7, reply, LB_POST));
    CHECK(lb_extension_reply(page, 0, 7, reply, LB_MESSAGE));
    size_t n;
    CHECK(lb_eval(page, INPUT("document.title"), result, sizeof(result), &n) == 0);
    CHECK(n == 4 && !memcmp(result, "7:21", 4));
    lb_close(page);
    return 0;
}

static int extension_route(void)
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_address(INPUT("http://localhost/menu")) == 0);
    const struct lb_preload scripts[] = {
        { { INPUT("(_s, _q, _o, post, slot) => { globalThis.order = () => { post(slot, 7, '21');"
                  "for (const invalid of [[0,8,'x',21], [slot,8,'',21], [0,8,'x',7,21],"
                  "  [slot,9,'https://notes.example/*',25], [0,9,'',24], [0,9,'a'.repeat(264),26]]) {"
                  "  try { post(...invalid) } catch { continue } throw Error('unexpected extension message');"
                  "} post(slot, 8, 'Tea\\n', 21); };"
                  "return (serial, json, _t, _r, kind) => { document.title = serial + ':' + (kind ?? JSON.parse(json)) }; }") }, 2 },
        { { INPUT("order()") }, 2 },
        { { INPUT("() => { globalThis.second = true; }") }, 2 },
    };
    struct lb_page* page = lb_open_with_scripts(INPUT("<!doctype html><title>Tea</title>"), scripts, 3);
    CHECK(page);
    uint8_t slot = 0;
    uint32_t serial = 0, tab = 0;
    uint8_t kind = 0;
    uint8_t result[4096];
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 2 && slot == 2 && serial == 7 && !memcmp(result, "21", 2));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 4 && slot == 2 && !tab &&
          serial == 8 && kind == 21 && !memcmp(result, "Tea\n", 4));
    serial = 0;
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 0 && !serial);
    struct lb_span reply = { INPUT("47") };
    CHECK(!lb_extension_reply(page, 0, 7, reply, LB_MESSAGE));
    CHECK(!lb_extension_reply(page, 1, 7, reply, LB_MESSAGE));
    CHECK(!lb_extension_reply(page, 2, 7, reply, LB_CONNECT));
    CHECK(!lb_extension_reply(page, 2, 7, reply, LB_BROADCAST));
    CHECK(!lb_extension_reply(page, 2, 7, reply, LB_DOCUMENT_REPLY));
    CHECK(!lb_extension_reply(page, 2, 7, reply, LB_UNANSWERED));
    CHECK(lb_extension_reply(page, 2, 7, (struct lb_span){ INPUT("") }, LB_UNANSWERED));
    size_t unanswered;
    CHECK(lb_eval(page, INPUT("document.title"), result, sizeof(result), &unanswered) == 0);
    CHECK(unanswered == 12 && !memcmp(result, "7:unanswered", 12));
    CHECK(lb_extension_reply(page, 2, 7, reply, LB_MESSAGE));
    size_t n;
    CHECK(lb_eval(page, INPUT("typeof order + '/' + document.title"), result, sizeof(result), &n) == 0);
    CHECK(n == 14 && !memcmp(result, "undefined/7:47", 14));
    bool observed = false;
    struct lb_span late = { INPUT("(_s, _q, _o, post, slot) => { globalThis.local = slot; }") };
    CHECK(lb_create_world(page, 1));
    CHECK(!lb_install_extension(page, 1, late) && !lb_install_extension(page, 2, late));
    CHECK(!lb_install_extension(page, 0, late) && !lb_install_extension(page, 33, late));
    CHECK(lb_inspect_extension(page, 1, 1, INPUT("false"), &observed, stop) == 1);
    CHECK(lb_inspect_extension(page, 32, 2, INPUT("false"), &observed, stop) == 1);
    CHECK(lb_install_extension(page, 32, late) && !lb_install_extension(page, 32, late));
    CHECK(!lb_create_world(page, 32));
    CHECK(lb_inspect_world(page, 32, INPUT("false"), &observed, stop) == 1 && !observed);
    CHECK(lb_inspect_extension(page, 32, 0, INPUT("false"), &observed, stop) == 1 && !observed);
    CHECK(lb_inspect_extension(page, 32, 3, INPUT("new Promise(done => globalThis.answer = done)"), &observed, stop) == 3);
    CHECK(lb_poll_awaited(page, 3, &observed, stop) == 3 && !observed);
    CHECK(lb_inspect_extension(page, 32, 4, INPUT("answer(local !== 32); false"), &observed, stop) == 2 && observed);
    observed = false;
    CHECK(lb_poll_awaited(page, 3, &observed, stop) == 2 && observed);
    observed = false;
    CHECK(lb_inspect_extension(page, 32, 5, INPUT("new Promise(() => {})"), &observed, stop) == 3);
    CHECK(lb_cancel_awaited(page, 5) && !lb_cancel_awaited(page, 5));
    CHECK(lb_inspect_extension(page, 32, 6, INPUT("document.title = 'late'; local !== 32 || typeof order !== 'undefined'"),
        &observed, stop) == 2 && observed);
    CHECK(lb_eval(page, INPUT("typeof local + '/' + document.title"), result, sizeof(result), &n) == 0);
    CHECK(n == 14 && !memcmp(result, "undefined/late", 14));
    lb_close(page);
    puts("PASS private extension world relay");
    return 0;
}

static int extension_worker(void)
{
    CHECK(lb_initialize_service() == 0);
    struct lb_span bootstrap = { INPUT("(_s, _q, _o, post) => (serial, json, tab, reply, event, window) => {"
        "if (event === 'sent') return post(0, 29, tab + ':' + json);"
        "if (event === 'command') return post(0, 32, tab + ':' + window + ':' + json);"
        "if (event === 'alarm' && tab === undefined) { post(0,30,json,22); return post(0,31,'30000\\n60000\\n' + json,23); }"
        "if (event === 'external') return post(0, serial, tab + ':' + window + ':' + json);"
        "if (event === 'connect') return post(0, serial, tab + ':' + json, 2);"
        "if (event === 'post') return post(0, serial, json, 2);"
        "if (event === 'disconnect') return post(0, serial, '', 3);"
        "if (event) return post(0, window, tab + ':' + event);"
        "if (reply) return post(0, serial, json);"
        "if (serial === 18) { post(0,33,'https://*/*',24); return post(0,34,'https://*/*',26); }"
        "if (serial === 17) return post(0,14,'Tea\\nSaved\\nicon',20);"
        "if (serial === 16) {"
        " const large = 'x'.repeat(4097), max = '\\u03c0'.repeat(4096);"
        " for (const args of [[0,7,large], [0,7,large,tab,2], [0,7,large,tab,3], [0,7,large,tab,4],"
        " [0,7,max + 'a',tab,1], [0,7,'x'.repeat(8193),tab,1]]) {"
        "  try { post(...args); } catch (error) { if (error instanceof TypeError) continue; throw error; }"
        "  throw new Error('accepted oversized extension data'); }"
        " return post(0,7,max,tab,1); }"
        "if (serial === 15) { (async () => {"
        " const asset = await fetch(new URL('/inject/code.js', self.location.href));"
        " const image = await fetch('http://127.0.0.1:41237/tile.png?q=1#part');"
        " const entry = await fetch('https://news.test/item/21.json', {credentials:'omit', redirect:'error'});"
        " const mode = {credentials:'include',cache:'no-store',redirect:'error'};"
        " const included = await fetch('https://news.test/item/22.json', mode);"
        " const blocked = await fetch('https://image.test/icon.png', mode).then(() => false, e => e instanceof TypeError);"
        " const local = {credentials:'omit',headers:{Authorization:'fixture'}};"
        " const read = await fetch('https://news.test/item/23.json', local);"
        " const denied = await fetch('https://news.test/item/24.json', local).then(() => false, e => e instanceof TypeError);"
        " const extra = await fetch('https://news.test/item/25.json', {headers:{'X-Other':'1'}}).then(() => false, e => e instanceof TypeError);"
        " post(0, serial, (await asset.text()) + ':' + image.headers.get('content-type') + ':'"
        " + new Uint8Array(await image.arrayBuffer())[1] + ':' + entry.headers.get('content-type') + ':' + (await entry.json()).id"
        " + ':' + (await included.json()).id + ':' + blocked + ':' + (await read.json()).id + ':' + denied + ':' + extra);"
        "})().catch(e => post(0,serial,String(e))); return; }"
        "if (serial === 14) return post(0,11,'21',5);"
        "if (serial === 13) return post(0,10,'',4);"
        "if (serial === 12) { post(0,6,'',12); post(0,7,'chrome-extension://a/doc',13);"
        " post(0,8,'',tab,14); post(0,9,'',23,15);"
        " post(0,10,'',16); post(0,11,'chrome-extension://a/doc',17); post(0,12,'',18);"
        " post(0,13,'a.txt\\nblob:test',19); return; }"
        "if (serial === 11) for (const args of [[0,7,'',2], [0,7,'x',3], [0,7,'',-1,7], [0,7,'x',tab,7],"
        " [0,7,'abc',tab,10], [1,7,'ON',tab,8], [0,7,'',tab,256], [0,7,'',20], [0,7,'x',tab,20], [1,7,'x',20],"
        " [0,7,'',22], [0,7,'',23], [1,7,'x',22], [1,7,'x',23]]) {"
        " try { post(...args); } catch (error) { if (error instanceof TypeError) continue; throw error; }"
        " throw new Error('accepted invalid extension route'); }"
        "if (serial === 11) { post(0, 3, 'ON', tab, 8); post(0, 4, '', tab, 7); post(0, 5, '', tab, 11); return; }"
        "if (serial === 9) return post(0, 1, 'a.js', tab, 2);"
        "if (serial === 10) return post(0, 2, '() => 42', tab, 1);"
        "globalThis.answer(serial, json, post, tab); }") };
    struct lb_span module = { INPUT("let count = 0; globalThis.answer = (serial, json, send, tab) => {"
        "if (tab !== (serial === 7 ? 123 : undefined)) throw new Error('bad sender');"
        "if (self instanceof ServiceWorkerGlobalScope) send(0, serial, JSON.stringify(++count * JSON.parse(json))); };") };
    CHECK(!lb_run_extension((struct lb_span) { INPUT("http://localhost/app.js") }, bootstrap, module, true));
    CHECK(!lb_run_extension((struct lb_span) { INPUT("chrome-extension://short/app.js") }, bootstrap, module, true));
    struct lb_span url = { INPUT("chrome-extension://abcdefghijklmnopabcdefghijklmnop/orders.js") };
    CHECK(lb_run_extension(url, bootstrap, module, false));
    CHECK(!lb_run_extension(url, bootstrap, module, true));
    struct lb_span input = { INPUT("21") };
    CHECK(!lb_notify_headers(123, input));
    CHECK(!lb_notify_alarm(input));
    CHECK(!lb_notify_command(123, 7, input));
    CHECK(!lb_notify_tab(123, 7, LB_TAB_LOADING));
    CHECK(!lb_extension_request(1, 0, input, LB_MESSAGE));
    enum lb_registration state = LB_SERVICE_IDLE;
    for (int i = 0; i < 32 && state != LB_SERVICE_ACTIVE; ++i) {
        uint32_t delay = 0;
        CHECK(!lb_step_dedicated(&delay));
        state = lb_take_service_state();
        CHECK(state >= LB_SERVICE_IDLE);
    }
    CHECK(state == LB_SERVICE_ACTIVE);
    CHECK(!lb_extension_request(0, 0, input, LB_MESSAGE));
    CHECK(!lb_extension_request(7, UINT32_MAX, input, LB_MESSAGE));
    CHECK(lb_extension_request(7, 123, input, LB_MESSAGE));
    CHECK(lb_extension_request(8, 0, input, LB_MESSAGE));
    uint8_t slot = 1;
    uint32_t serial = 0, tab = 0;
    uint8_t kind = 0;
    uint8_t result[4096];
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 2 && !slot && serial == 7 && !memcmp(result, "21", 2));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 2 && !slot && serial == 8 && !memcmp(result, "42", 2));
    struct lb_span empty = { INPUT("") };
    CHECK(!lb_extension_request(1, 43, input, LB_POST));
    CHECK(!lb_extension_request(1, 0, empty, LB_POST));
    CHECK(!lb_extension_request(1, 0, input, LB_DISCONNECT));
    CHECK(lb_extension_request(1, 43, input, LB_CONNECT));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 5 && !slot && serial == 1 && !tab && kind == LB_POST && !memcmp(result, "43:21", 5));
    CHECK(lb_extension_request(1, 0, input, LB_POST));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 2 && serial == 1 && !tab && kind == LB_POST && !memcmp(result, "21", 2));
    CHECK(lb_extension_request(1, 0, empty, LB_DISCONNECT));
    serial = 0;
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, NULL, 0) == 0 && serial == 1 && !tab && kind == LB_DISCONNECT);
    CHECK(!lb_notify_tab(0, 7, LB_TAB_LOADING) && !lb_notify_tab(123, UINT32_MAX, LB_TAB_REMOVED));
    CHECK(!lb_notify_headers(0, input) && !lb_notify_headers(UINT32_MAX, input));
    CHECK(!lb_notify_headers(123, empty));
    CHECK(lb_notify_headers(123, input));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 6 && !slot && !tab && !kind
        && serial == 29 && !memcmp(result, "123:21", 6));
    CHECK(!lb_notify_alarm(empty));
    CHECK(lb_notify_alarm(input));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 2 && !slot && !tab && kind == 22
        && serial == 30 && !memcmp(result, "21", 2));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 14 && !slot && !tab && kind == 23
        && serial == 31 && !memcmp(result, "30000\n60000\n21", 14));
    CHECK(lb_extension_request(18, 0, input, LB_MESSAGE));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 11 && !slot && !tab
        && kind == 24 && serial == 33 && !memcmp(result, "https://*/*", 11));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 11 && !slot && !tab
        && kind == 26 && serial == 34 && !memcmp(result, "https://*/*", 11));
    struct lb_span site = { INPUT("https://shop.test/menu") };
    CHECK(!lb_external_message(0, 123, site, input));
    CHECK(!lb_external_message(1, 0, site, input));
    CHECK(!lb_external_message(1, 123, empty, input));
    CHECK(!lb_external_message(1, 123, site, empty));
    CHECK(lb_external_message(1, 123, site, input));
    char const external[] = "123:https://shop.test/menu:21";
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == sizeof(external) - 1 && !slot && !tab && !kind
        && serial == 1 && !memcmp(result, external, sizeof(external) - 1));
    CHECK(!lb_notify_tab(UINT32_MAX, 7, LB_TAB_COMPLETE) && !lb_notify_tab(123, 0, LB_TAB_REMOVED));
    CHECK(!lb_notify_tab(123, 7, 0));
    CHECK(!lb_notify_command(0, 7, input) && !lb_notify_command(123, UINT32_MAX, input));
    CHECK(!lb_notify_command(123, 7, empty) && !lb_notify_command(123, 7, (struct lb_span) { INPUT("bad name") }));
    CHECK(lb_notify_command(123, 7, (struct lb_span) { INPUT("save-page") }));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 15 && !slot && serial == 32 && !memcmp(result, "123:7:save-page", 15));
    CHECK(lb_notify_tab(123, 7, LB_TAB_LOADING));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 11 && !slot && serial == 7 && !memcmp(result, "123:loading", 11));
    CHECK(lb_notify_tab(123, 8, LB_TAB_COMPLETE));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 12 && !slot && serial == 8 && !memcmp(result, "123:complete", 12));
    CHECK(lb_notify_tab(123, 9, LB_TAB_REMOVED));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 11 && !slot && serial == 9 && !memcmp(result, "123:removed", 11));
    CHECK(lb_extension_request(9, 123, input, LB_MESSAGE) && lb_extension_request(10, 12, input, LB_MESSAGE));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 4 && !slot && serial == 1 && tab == 123 && kind == 2 && !memcmp(result, "a.js", 4));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 8 && !slot && serial == 2 && tab == 12 && kind == 1 && !memcmp(result, "() => 42", 8));
    CHECK(lb_extension_request(16, 12, input, LB_MESSAGE));
    uint8_t source[8192];
    serial = 0;
    result[0] = 0;
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, NULL, 0) == sizeof(source) && !serial);
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == sizeof(source) && !serial && !result[0]);
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, source, sizeof(source)) == sizeof(source) && !slot && serial == 7 && tab == 12 && kind == 1);
    for (size_t i = 0; i < sizeof(source); i += 2)
        CHECK(source[i] == 0xcf && source[i + 1] == 0x80);
    CHECK(lb_extension_request(11, 43, input, LB_MESSAGE));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 2 && !slot && serial == 3 && tab == 43 && kind == 8 && !memcmp(result, "ON", 2));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 0 && !slot && serial == 4 && tab == 43 && kind == 7);
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 0 && !slot && serial == 5 && tab == 43 && kind == 11);
    CHECK(!lb_extension_request(14, 0, input, LB_BROADCAST));
    CHECK(!lb_extension_request(14, 0, input, LB_DOCUMENT_REPLY));
    CHECK(lb_extension_request(14, 0, input, LB_MESSAGE));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 2 && !slot && !tab && serial == 11 && kind == LB_BROADCAST);
    CHECK(!lb_extension_request(13, 0, empty, LB_UNANSWERED));
    CHECK(lb_extension_request(13, 0, input, LB_MESSAGE));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 0 && !slot && !tab && serial == 10 && kind == LB_UNANSWERED);
    CHECK(lb_extension_request(12, 43, input, LB_MESSAGE));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 0 && !slot && !tab && serial == 6 && kind == 12);
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 24 && !slot && !tab && serial == 7 && kind == 13 &&
          !memcmp(result, "chrome-extension://a/doc", 24));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 0 && !slot && tab == 43 && serial == 8 && kind == 14);
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 0 && !slot && tab == 23 && serial == 9 && kind == 15);
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 0 && !slot && !tab && serial == 10 && kind == 16);
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 24 && !slot && !tab && serial == 11 && kind == 17 &&
          !memcmp(result, "chrome-extension://a/doc", 24));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 0 && !slot && !tab && serial == 12 && kind == 18);
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 15 && !slot && !tab && serial == 13 && kind == 19 &&
          !memcmp(result, "a.txt\nblob:test", 15));
    CHECK(lb_extension_request(17, 0, input, LB_MESSAGE));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 14 && !slot && !tab && serial == 14 && kind == 20 &&
          !memcmp(result, "Tea\nSaved\nicon", 14));
    CHECK(lb_extension_result(1, input) && lb_extension_result(2, (struct lb_span){ INPUT("") }));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 2 && !slot && !tab && serial == 1 && !memcmp(result, "21", 2));
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == 0 && !slot && !tab && serial == 2);
    CHECK(lb_extension_request(15, 0, input, LB_MESSAGE));
    const char* references[] = { "/inject/code.js", "http://127.0.0.1:41237/tile.png?q=1",
        "https://news.test/item/21.json", "https://news.test/item/22.json", "https://image.test/icon.png",
        "https://news.test/item/23.json", "https://news.test/item/24.json" };
    for (size_t i = 0; i < sizeof(references) / sizeof(*references); ++i) {
        uint64_t transfer = 0;
        uint32_t destination = 0;
        size_t length = 0;
        for (int turn = 0; turn < 32 && !transfer; ++turn) {
            uint32_t delay;
            CHECK(!lb_step_dedicated(&delay));
            CHECK(!lb_take_request(NULL, &destination, &transfer, result, sizeof(result), &length));
        }
        CHECK(transfer && destination == (i >= 5 ? LB_INTERCEPT_EXTENSION_READ : LB_REQUEST_FETCH) && length == strlen(references[i])
              && !memcmp(references[i], result, length));
        if (!i)
            CHECK(!lb_response(NULL, transfer, 200, LB_RESPONSE_TEXT, INPUT("bundle")));
        else if (i == 6)
            CHECK(!lb_network_error(NULL, transfer));
        else if (i == 5) {
            CHECK(lb_response(NULL, transfer, 200, LB_RESPONSE_PNG, INPUT("x")) == 1);
            CHECK(lb_response(NULL, transfer, 404, LB_RESPONSE_JSON, INPUT("{}")) == 1);
            CHECK(!lb_response(NULL, transfer, 200, LB_RESPONSE_JSON, INPUT("{\"id\":23}")));
        } else if (i == 1 || i == 4)
            CHECK(!lb_response(NULL, transfer, 200, LB_RESPONSE_PNG, INPUT("\0\xff")));
        else if (i == 3)
            CHECK(!lb_response(NULL, transfer, 200, LB_RESPONSE_JSON, INPUT("{\"id\":22}")));
        else {
            CHECK(lb_response(NULL, transfer, 200, LB_RESPONSE_JSON, INPUT("\xff")) == 1);
            CHECK(!lb_response(NULL, transfer, 200, LB_RESPONSE_JSON, INPUT("{\"id\":21}")));
        }
    }
    for (int i = 0; i < 8; ++i) {
        uint32_t delay;
        CHECK(!lb_step_dedicated(&delay));
    }
    const char expected[] = "bundle:image/png:255:application/json:21:22:true:23:true:true";
    CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == sizeof(expected) - 1 &&
          !slot && !tab && serial == 15 && !memcmp(result, expected, sizeof(expected) - 1));
    lb_clear_extension();
    CHECK(!lb_notify_tab(123, 7, LB_TAB_REMOVED));
    CHECK(!lb_extension_request(9, 0, input, LB_MESSAGE));
    puts("PASS installed module service worker");
    return 0;
}

static bool client_record(void* settings, struct lb_span source, struct lb_span origin, void* context, struct lb_span data)
{
    const char site[] = "chrome-extension://abcdefghijklmnopabcdefghijklmnop";
    ++*(unsigned*)context;
    return settings && data.length == 3 && !memcmp(data.data, "tea", 3)
        && origin.length == sizeof(site) - 1 && !memcmp(origin.data, site, origin.length)
        && source.length == origin.length + 10 && !memcmp(source.data + origin.length, "/orders.js", 10);
}

static bool copy_receipt(void* context, const uint8_t* bytes, size_t size)
{
    ++*(unsigned*)context;
    return size == 3 && bytes && bytes[0] == 1 && !bytes[1] && bytes[2] == 255;
}

static int extension_document(void)
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_install_resources(extension_asset));
    CHECK(lb_address(INPUT("chrome-extension://abc/options.html")) != 0);
    CHECK(lb_address(INPUT("chrome-extension://abcdefghijklmnopabcdefghijklmnox/options.html")) != 0);
    CHECK(lb_address(INPUT("chrome-extension://abcdefghijklmnopabcdefghijklmnop:8080/options.html")) != 0);
    CHECK(lb_address(INPUT("chrome-extension://abcdefghijklmnopabcdefghijklmnop/options.html")) == 0);
    CHECK(lb_install_services(service));
    const struct lb_preload scripts[] = {
        { { INPUT("(send, query, options, post, slot) => { globalThis.action = () => query() === '[]' && options() === undefined;"
                  "for (const kind of [24,25,26]) post(slot, kind + 1, 'https://notes.example/*', kind);"
                  "globalThis.settings = () => {"
                  "send(null, JSON.stringify({X:47,Y:0})); return send('absent') === undefined && JSON.parse(send('X')) === 47; }; }") }, 0 },
        { { INPUT("send => { globalThis.second = true; }") }, 0 },
    };
    struct lb_page* page = lb_open_with_scripts(INPUT("<!doctype html><title>Options</title><link rel=stylesheet href=test.css>"
        "<div id=sheet></div><script>document.title='inline'</script><script src=test.js></script>"
        "<script type=module src=module.js></script>"), scripts, 2);
    CHECK(page && resources == 2 && extension_assets == 5);
    CHECK(extension_entries == 2 && extension_imports == 1);
    uint8_t result[128];
    size_t n;
    CHECK(lb_eval(page, INPUT("[location.origin, document.title, resourceWidth, imported].join('|')"), result, sizeof(result), &n) == 0);
    const char* expected = "chrome-extension://abcdefghijklmnopabcdefghijklmnop|Options|31|29";
    CHECK(n == strlen(expected) && !memcmp(result, expected, n));
    const char* pattern = "https://notes.example/*";
    for (uint8_t op = 24; op <= 26; ++op) {
        uint8_t slot = 1, kind = 0;
        uint32_t tab = 1, serial = 0;
        CHECK(lb_take_extension(&slot, &serial, &tab, &kind, result, sizeof(result)) == strlen(pattern));
        CHECK(!slot && !tab && serial == (uint32_t)op + 1 && kind == op && !memcmp(result, pattern, strlen(pattern)));
    }
    unsigned deliveries = 0;
    struct lb_span origin_worker = { INPUT("chrome-extension://abcdefghijklmnopabcdefghijklmnop/orders.js") };
    struct lb_span foreign_worker = { INPUT("chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/orders.js") };
    struct lb_span body = { INPUT("tea") };
    CHECK(!lb_client_message(page, foreign_worker, &deliveries, body, client_record));
    CHECK(!lb_client_message(page, origin_worker, &deliveries, (struct lb_span){ 0 }, client_record));
    CHECK(lb_client_message(page, origin_worker, &deliveries, body, client_record) && deliveries == 1);
    unsigned copies = 0;
    CHECK(lb_eval(page, INPUT("globalThis.receipt=URL.createObjectURL(new Blob([new Uint8Array([1,0,255])]))"), result, sizeof(result), &n) == 0);
    CHECK(n && n <= sizeof(result));
    struct lb_span receipt = { result, n };
    CHECK(lb_read_extension_blob(page, receipt, &copies, copy_receipt) && copies == 1);
    CHECK(!lb_read_extension_blob(page, (struct lb_span) { INPUT("https://example.test/") }, &copies, copy_receipt));
    uint8_t released[8];
    CHECK(lb_eval(page, INPUT("URL.revokeObjectURL(receipt);'done'"), released, sizeof(released), &n) == 0);
    CHECK(!lb_read_extension_blob(page, receipt, &copies, copy_receipt) && copies == 1);
    CHECK(lb_eval(page, INPUT("const late = document.createElement('script'); late.src='late.js';"
        "late.onerror = () => { document.title = 'refused' }; document.head.append(late); 'queued'"), result, sizeof(result), &n) == 0);
    uint32_t kind;
    uint64_t serial;
    CHECK(lb_take_request(page, &kind, &serial, result, sizeof(result), &n) == 0 && !serial && !n);
    CHECK(lb_eval(page, INPUT("document.title"), result, sizeof(result), &n) == 0);
    CHECK(extension_assets == 5 && n == 7 && !memcmp(result, "refused", n));
    CHECK(lb_eval(page, INPUT("String(!globalThis.second && settings() && action())"), result, sizeof(result), &n) == 0);
    CHECK(n == 4 && !memcmp(result, "true", n));
    deny = true;
    CHECK(lb_eval(page, INPUT("try { action(); 'missed' } catch (e) { e.name }"), result, sizeof(result), &n) == 0);
    CHECK(n == 9 && !memcmp(result, "TypeError", n));
    CHECK(lb_eval(page, INPUT("try { settings(); 'missed' } catch (e) { e.name }"), result, sizeof(result), &n) == 0);
    CHECK(n == 9 && !memcmp(result, "TypeError", n));
    CHECK(!lb_take_popup_close(page));
    CHECK(lb_eval(page, INPUT("window.close(); 'requested'"), result, sizeof(result), &n) == 0);
    CHECK(lb_take_popup_close(page) && !lb_take_popup_close(page));
    lb_close(page);
    puts("PASS extension origin, packaged scripts, stylesheet and private storage");
    return 0;
}

static int blank_history(void)
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_address(INPUT("about:blank")) == 0);
    struct lb_page* page = lb_open(INPUT("<title>Blank</title><script>var controlled = navigator.webdriver</script>"));
    CHECK(page);
    size_t n;
    uint8_t result[256];
    CHECK(lb_eval(page, INPUT("var changes = []; onhashchange=e=>changes.push(e.newURL);"
        "String(controlled === true && history.length === 1)"), result, sizeof(result), &n) == 0);
    CHECK(n == 4 && !memcmp(result, "true", n));
    CHECK(lb_navigate_fragment(page, INPUT("about:blank")) == 1);
    CHECK(lb_navigate_fragment(page, INPUT("about:blank?query#other")) == 1);
    CHECK(lb_navigate_fragment(page, INPUT("http://127.0.0.1:8080/start#other")) == 1);
    CHECK(lb_navigate_fragment(page, INPUT("about:blank#bad url")) == 1);
    CHECK(lb_navigate_fragment(page, INPUT("about:blank#:~:text=other")) == 1);
    CHECK(lb_navigate_fragment(page, INPUT("about:blank#second")) == 0);
    CHECK(lb_navigate_fragment(page, INPUT("about:blank#second")) == 0);
    CHECK(lb_navigate_fragment(page, INPUT("about:blank#")) == 0);
    CHECK(lb_eval(page, INPUT("[document.URL,location.origin,history.length,changes.join(',')].join('|')"),
        result, sizeof(result), &n) == 0);
    const char* expected = "about:blank#|null|4|about:blank#second,about:blank#";
    CHECK(n == strlen(expected) && !memcmp(result, expected, n));
    CHECK(lb_eval(page, INPUT("onhashchange = () => history.replaceState(1, '', '#other'); 'armed'"),
        result, sizeof(result), &n) == 0);
    CHECK(lb_navigate_fragment(page, INPUT("about:blank#replaced")) == 3);
    lb_close(page);
    CHECK(lb_navigate_fragment(page, INPUT("about:blank#done")) == 1);
    puts("PASS blank history");
    return 0;
}

static int keyboard(void)
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_address(INPUT("http://127.0.0.1:8080/edit")) == 0);
    struct lb_page* page = lb_open(INPUT("<!doctype html><input id=field><input id=other><script>"
        "field.focus();window.keys=[];"
        "for(const type of ['keydown','keypress','keyup'])"
        "  field.addEventListener(type,e=>keys.push([e.type,e.key,e.isTrusted].join(':')));"
        "field.onbeforeinput=e=>{if(e.data==='b')e.preventDefault()};"
        "field.onkeydown=e=>{if(e.key==='c')e.preventDefault()};"
        "field.onkeypress=e=>{if(e.key==='d')other.focus()};"
        "field.oninput=e=>{if(!e.isTrusted)keys.push('untrusted')};</script>"));
    CHECK(page);
    const uint16_t text[] = {0xe9, 0xd83c, 0xdf31};
    uint8_t result[160];
    size_t n;
    CHECK(lb_keyboard(NULL, LB_KEY_DOWN, 'a', NULL, 0) == 1);
    CHECK(lb_keyboard(page, LB_INSERT, 0, NULL, 1) == 1);
    CHECK(lb_keyboard(page, LB_INSERT, 0, text, 4097) == 1);
    CHECK(lb_keyboard(page, LB_KEY_DOWN, 'a', text, 1) == 1);
    CHECK(lb_keyboard(page, LB_KEY_DOWN, 0xff, NULL, 0) == 1);
    CHECK(lb_keyboard(page, LB_KEY_CHAR, 0xff, NULL, 0) == 1);
    CHECK(lb_keyboard(page, LB_KEY_UP, 0xff, NULL, 0) == 1);
    CHECK(lb_keyboard(page, LB_KEY_CHAR, 'a', text, 0) == 1);
    CHECK(lb_keyboard(page, LB_SELECT_ALL_UP + 1, 'a', NULL, 0) == 1);
    CHECK(lb_keyboard(page, LB_SELECT_ALL_DOWN, 'b', NULL, 0) == 1);
    CHECK(lb_keyboard(page, LB_SELECT_ALL_UP, 'b', NULL, 0) == 1);
    CHECK(lb_keyboard(page, LB_SELECT_ALL_DOWN, 'a', text, 1) == 1);
    CHECK(lb_keyboard(page, LB_KEY_RAW_DOWN, 'a', NULL, 0) == 0);
    CHECK(lb_eval(page, INPUT("keys.join('|')+'|'+field.value"), result, sizeof(result), &n) == 0);
    const char* first = "keydown:a:true|";
    CHECK(n == strlen(first) && !memcmp(result, first, n));
    CHECK(lb_keyboard(page, LB_KEY_CHAR, 'a', NULL, 0) == 0);
    CHECK(lb_keyboard(page, LB_KEY_UP, 'a', NULL, 0) == 0);
    CHECK(lb_keyboard(page, LB_INSERT, 0, text, 3) == 0);
    CHECK(lb_eval(page, INPUT("keys.join('|')+'|'+field.value"), result, sizeof(result), &n) == 0);
    const char* typed = "keydown:a:true|keypress:a:true|keyup:a:true|aé🌱";
    CHECK(n == strlen(typed) && !memcmp(result, typed, n));
    CHECK(lb_eval(page, INPUT("field.setSelectionRange(1,1);keys.length=0;"
        "field.addEventListener('keydown',e=>{if(e.ctrlKey)e.preventDefault()},{once:true});'ready'"),
        result, sizeof(result), &n) == 0);
    for (int canceled = 1; canceled >= 0; --canceled) {
        CHECK(lb_keyboard(page, LB_SELECT_ALL_DOWN, 'a', NULL, 0) == 0);
        CHECK(lb_keyboard(page, LB_SELECT_ALL_UP, 'a', NULL, 0) == 0);
        CHECK(lb_eval(page, INPUT("[document.activeElement.id,field.selectionStart,field.selectionEnd,"
            "keys.splice(0).join('|')].join('|')"), result, sizeof(result), &n) == 0);
        const char* expected = canceled ? "field|1|1|keydown:a:true|keyup:a:true" : "field|0|4|keydown:a:true|keyup:a:true";
        CHECK(n == strlen(expected) && !memcmp(result, expected, n));
    }
    CHECK(lb_eval(page, INPUT("field.setSelectionRange(4,4);'ready'"), result, sizeof(result), &n) == 0);
    CHECK(lb_keyboard(page, LB_KEY_DOWN, 'b', NULL, 0) == 0);
    CHECK(lb_keyboard(page, LB_KEY_UP, 'b', NULL, 0) == 0);
    CHECK(lb_keyboard(page, LB_KEY_DOWN, 'c', NULL, 0) == 0);
    CHECK(lb_keyboard(page, LB_KEY_UP, 'c', NULL, 0) == 0);
    CHECK(lb_eval(page, INPUT("field.value"), result, sizeof(result), &n) == 0);
    CHECK(n == strlen("aé🌱") && !memcmp(result, "aé🌱", n));
    CHECK(lb_keyboard(page, LB_KEY_RAW_DOWN, 'd', NULL, 0) == 0);
    CHECK(lb_keyboard(page, LB_KEY_CHAR, 'd', NULL, 0) == 0);
    CHECK(lb_keyboard(page, LB_KEY_UP, 'd', NULL, 0) == 0);
    CHECK(lb_eval(page, INPUT("document.activeElement.id+'|'+field.value+'|'+other.value"), result, sizeof(result), &n) == 0);
    const char* moved = "other|aé🌱|";
    CHECK(n == strlen(moved) && !memcmp(result, moved, n));
    CHECK(lb_eval(page, INPUT("field.value='';field.focus();field.onkeydown=e=>other.focus();'ready'"),
        result, sizeof(result), &n) == 0);
    CHECK(lb_keyboard(page, LB_KEY_DOWN, 'f', NULL, 0) == 0);
    CHECK(lb_keyboard(page, LB_KEY_UP, 'f', NULL, 0) == 0);
    CHECK(lb_eval(page, INPUT("[document.activeElement.id,field.value,other.value].join('|')"),
        result, sizeof(result), &n) == 0);
    CHECK(n == strlen("other||f") && !memcmp(result, "other||f", n));
    CHECK(lb_eval(page, INPUT("field.focus();other.value='';field.onbeforeinput=e=>other.focus();'ready'"),
        result, sizeof(result), &n) == 0);
    CHECK(lb_keyboard(page, LB_INSERT, 0, text, 1) == 0);
    CHECK(lb_eval(page, INPUT("[document.activeElement.id,field.value,other.value].join('|')"),
        result, sizeof(result), &n) == 0);
    CHECK(n == strlen("other||é") && !memcmp(result, "other||é", n));
    CHECK(lb_eval(page, INPUT("field.focus();field.onbeforeinput=null;window.edit='';"
        "field.oninput=e=>window.edit=e.type+':'+e.isTrusted;"
        "field.onkeydown=e=>{e.preventDefault();document.execCommand('insertText',false,'Z')};'ready'"),
        result, sizeof(result), &n) == 0);
    CHECK(lb_keyboard(page, LB_KEY_DOWN, 'z', NULL, 0) == 0);
    CHECK(lb_keyboard(page, LB_KEY_UP, 'z', NULL, 0) == 0);
    CHECK(lb_eval(page, INPUT("window.edit+':'+field.value"), result, sizeof(result), &n) == 0);
    CHECK(n == strlen("input:true:Z") && !memcmp(result, "input:true:Z", n));
    CHECK(lb_eval(page, INPUT("window.edits=[];field.onbeforeinput=field.oninput="
        "e=>edits.push([e.type,e.inputType,e.data==='',e.isTrusted].join(':'));'ready'"),
        result, sizeof(result), &n) == 0);
    CHECK(lb_keyboard(page, LB_INSERT, 0, text, 0) == 0);
    CHECK(lb_eval(page, INPUT("field.value+'|'+edits.length"), result, sizeof(result), &n) == 0);
    CHECK(n == 3 && !memcmp(result, "Z|0", n));
    CHECK(lb_eval(page, INPUT("field.select();'selected'"), result, sizeof(result), &n) == 0);
    CHECK(lb_keyboard(page, LB_INSERT, 0, text, 0) == 0);
    CHECK(lb_eval(page, INPUT("field.value+'|'+edits.join('|')"), result, sizeof(result), &n) == 0);
    const char* cleared = "|beforeinput:insertText:true:true|input:insertText:true:true";
    CHECK(n == strlen(cleared) && !memcmp(result, cleared, n));
    CHECK(lb_eval(page, INPUT("field.onkeydown=field.onbeforeinput=field.oninput=null;keys.length=0;"
        "window.shifted=[];for(const type of ['keydown','keypress','keyup'])"
        "field.addEventListener(type,e=>shifted.push(e.shiftKey),{once:true});'ready'"),
        result, sizeof(result), &n) == 0);
    CHECK(lb_keyboard(page, LB_KEY_DOWN, 'A', NULL, 0) == 1);
    CHECK(lb_keyboard(page, LB_KEY_CHAR, '\b', NULL, 0) == 1);
    CHECK(lb_keyboard(page, LB_KEY_RAW_DOWN, 'A', NULL, 0) == 0);
    CHECK(lb_keyboard(page, LB_KEY_CHAR, 'A', NULL, 0) == 0);
    CHECK(lb_keyboard(page, LB_KEY_UP, 'A', NULL, 0) == 0);
    CHECK(lb_eval(page, INPUT("field.value+'|'+keys.join('|')+'|'+shifted.join(',')"), result, sizeof(result), &n) == 0);
    const char* shifted = "A|keydown:A:true|keypress:A:true|keyup:A:true|true,true,true";
    CHECK(n == strlen(shifted) && !memcmp(result, shifted, n));
    CHECK(lb_keyboard(page, LB_KEY_DOWN, '\b', NULL, 0) == 0);
    CHECK(lb_keyboard(page, LB_KEY_UP, '\b', NULL, 0) == 0);
    CHECK(lb_eval(page, INPUT("field.value"), result, sizeof(result), &n) == 0 && n == 0);
    lb_close(page);
    CHECK(lb_keyboard(page, LB_KEY_DOWN, 'a', NULL, 0) == 1);
    puts("PASS trusted keys and text");
    return 0;
}
#endif

#ifdef LB_MANUAL_TICK
static int tree_shape(bool nest)
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_address(INPUT("http://127.0.0.1:8080/tree")) == 0);
    struct lb_page* page = lb_open(INPUT("<!doctype html><body style='width:400px'>"));
    CHECK(page);
    uint8_t result[32];
    size_t length;
    CHECK(lb_eval(page, INPUT(
        "const nodes = Array.from({length:768}, () => document.createElement('div'));"
        "document.body.append(...nodes);"
        "document.body.childElementCount + ':' + nodes.at(-1).offsetWidth"
    ), result, sizeof(result), &length) == 0);
    CHECK(length == 7 && !memcmp(result, "768:400", 7));
    if (nest) {
        CHECK(lb_eval(page, INPUT(
            "for (let i = 1; i < nodes.length; ++i) nodes[i - 1].append(nodes[i]);"
            "String(nodes.at(-1).offsetWidth)"
        ), result, sizeof(result), &length) == 0);
        fputs("deep reparenting escaped the render stack guard\n", stderr);
        return 1;
    }
    lb_close(page);
    puts("PASS wide publication");
    return 0;
}
static uint32_t submission(uint32_t kind, const uint8_t* path, size_t size, void* context, lb_resource_sink emit)
{
    ++resources;
    if (kind != LB_CHILD_DOCUMENT)
        return 0;
    if (resources == 1) {
        static const char fields[] = "/submit?q=%D7%90&q.dir=rtl&tag=a%2Fb&tag=%CE%B2";
        if (size != sizeof(fields) - 1 || memcmp(path, fields, size))
            return 0;
    } else if (resources != 2 || size != 4096 || memcmp(path, "/query?", 7)) {
        return 0;
    }
    return emit(context, INPUT("<!doctype html><body>loaded")) ? resources : 0;
}

static bool visit_result(void* state, uint64_t key, uint32_t source, uint32_t serial, struct lb_span name)
{
    uint64_t* result = state;
    if (!key || source != LB_FETCHED_DOCUMENT || serial != 1 || !same_text(name, "results") || *result)
        return false;
    *result = key;
    return true;
}

static int child_form(void)
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_install_resources(submission));
    CHECK(lb_address(INPUT("http://127.0.0.1:8080/start")) == 0);
    struct lb_page* page = lb_open(INPUT("<!doctype html><meta charset=utf-8>"
        "<form action='/submit?old' target=results><input name=q dir=auto value='&#x5d0;' dirname=q.dir>"
        "<input name=tag value='a/b'><input name=tag value='&#x3b2;'><button>send</button></form>"
        "<iframe name=results></iframe><script>document.querySelector('button').click()</script>"));
    CHECK(page);
    uint64_t serial;
    uint32_t destination;
    uint8_t result[8192];
    size_t size;
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &size) == 0 && !serial);
    CHECK(resources == 1);
    uint64_t key = 0;
    CHECK(lb_local_frames(page, &key, visit_result) && key);
    CHECK(!lb_local_frames(page, &key, visit_result));
    uint64_t again = 0;
    CHECK(lb_local_frames(page, &again, visit_result) && again == key);
    CHECK(lb_eval(page, INPUT("frames[0].document.body.textContent+'|'+frames[0].location.href"),
        result, sizeof(result), &size) == 0);
    static const char expected[] = "loaded|http://127.0.0.1:8080/submit?q=%D7%90&q.dir=rtl&tag=a%2Fb&tag=%CE%B2";
    CHECK(size == sizeof(expected) - 1 && !memcmp(result, expected, size));
    CHECK(lb_eval(page, INPUT("function add(n) { const f=document.createElement('iframe');"
        "f.src='/query?'+'x'.repeat(n-7);document.body.append(f); } add(4096);'added'"),
        result, sizeof(result), &size) == 0);
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &size) == 0 && !serial);
    CHECK(resources == 2);
    CHECK(lb_eval(page, INPUT("frames[1].document.body.textContent+'|'+frames[1].location.search.length"),
        result, sizeof(result), &size) == 0);
    CHECK(size == strlen("loaded|4090") && !memcmp(result, "loaded|4090", size));
    CHECK(lb_serialize(page, result, sizeof(result), &size) == 0 && size > 0);
    CHECK(lb_eval(page, INPUT("add(4097);'added'"), result, sizeof(result), &size) == 0);
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &size) == 0 && !serial);
    CHECK(resources == 2);
    CHECK(lb_serialize(page, result, sizeof(result), &size) == 2 && !size);
    CHECK(lb_eval(page, INPUT("const framesNow=document.querySelectorAll('iframe');"
        "framesNow[2].remove();framesNow[1].remove();framesNow[0].src='/replacement';'rejected'"),
        result, sizeof(result), &size) == 0);
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &size) == 0 && !serial);
    again = 0;
    CHECK(resources == 2 && lb_local_frames(page, &again, visit_result) && again == key);
    lb_close(page);
    puts("PASS form target and child URL limits");
    return 0;
}

static int script_links(void)
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_address(INPUT("http://127.0.0.1:8080/start")) == 0);
    struct lb_page* page = lb_open(INPUT("<!doctype html><meta charset=utf-8><body>"
        "<a id=plain href='javascript:void ran.push(\"link\")'>a</a>"
        "<a id=stopped href='javascript:void ran.push(\"stopped\")'>b</a>"
        "<a id=text href='javascript:\"replacement\"'>c</a><iframe></iframe>"
        "<script>var ran=[];const entries=history.length;stopped.onclick=e=>e.preventDefault();"
        "plain.click();stopped.click();ran.push('sync');"
        "frames[0].location='javascript:void parent.ran.push(\"frame\")'</script>"));
    CHECK(page);
    uint64_t serial;
    uint32_t destination;
    uint8_t result[8192];
    size_t size;
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &size) == 0 && !serial);
    CHECK(lb_eval(page, INPUT("ran.join()+'|'+location.href+'|'+(history.length-entries)"),
        result, sizeof(result), &size) == 0);
    static const char expected[] = "sync,link,frame|http://127.0.0.1:8080/start|0";
    CHECK(size == sizeof(expected) - 1 && !memcmp(result, expected, size));
    uint32_t mode;
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &size) == 0 && mode == LB_NAVIGATION_NONE);
    CHECK(lb_serialize(page, result, sizeof(result), &size) == 0 && size > 0);
    CHECK(lb_eval(page, INPUT("document.getElementById('text').click();'clicked'"),
        result, sizeof(result), &size) == 0);
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &size) == 0 && !serial);
    CHECK(lb_serialize(page, result, sizeof(result), &size) == 2 && !size);
    lb_close(page);
    puts("PASS javascript links");
    return 0;
}

#endif

static int encoded_document(uint8_t encoding)
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_address(INPUT("about:blank")) == 0);
    CHECK(!lb_open_encoded(INPUT("<p>x"), NULL, 0, 255));
    CHECK(!lb_open_encoded(INPUT("<p>\xff"), NULL, 0, LB_UTF8));
    struct lb_preload invalid = { { INPUT("\xff") }, 0 };
    CHECK(!lb_open_encoded(INPUT("<p>x"), &invalid, 1, encoding));
    struct lb_preload preload = { { INPUT("window.before = document.characterSet") }, 0 };
    struct lb_page* page = lb_open_encoded(INPUT("<!doctype html><p>\xe8\xa4"), &preload, 1, encoding);
    CHECK(page);
    uint8_t result[128];
    size_t size;
    CHECK(lb_eval(page, INPUT("[before,document.characterSet,...Array.from(document.body.textContent,c=>c.codePointAt(0))].join('|')"),
        result, sizeof(result), &size) == 0);
    const char* expected = encoding == LB_WINDOWS_1250 ? "windows-1250|windows-1250|269|164"
        : encoding == LB_WINDOWS_1252 ? "windows-1252|windows-1252|232|164"
                                     : "ISO-8859-15|ISO-8859-15|232|8364";
    CHECK(size == strlen(expected) && !memcmp(result, expected, size));
    lb_close(page);
    return 0;
}

int main(int argc, char** argv)
{
    if (argc == 2 && !strcmp(argv[1], "--windows-1250"))
        return encoded_document(LB_WINDOWS_1250);
    if (argc == 2 && !strcmp(argv[1], "--windows-1252"))
        return encoded_document(LB_WINDOWS_1252);
    if (argc == 2 && !strcmp(argv[1], "--iso-8859-15"))
        return encoded_document(LB_ISO_8859_15);
#ifdef LB_MANUAL_TICK
    if (argc == 2 && !strcmp(argv[1], "--font"))
        return font_document();
    if (argc == 2 && !strcmp(argv[1], "--extension-worker"))
        return extension_worker();
    if (argc == 2 && !strcmp(argv[1], "--external-message"))
        return external_message();
    if (argc == 2 && !strcmp(argv[1], "--extension-route"))
        return extension_route();
    if (argc == 2 && !strcmp(argv[1], "--extension"))
        return extension_document();
    if (argc == 2 && !strcmp(argv[1], "--blank-history"))
        return blank_history();
    if (argc == 2 && !strcmp(argv[1], "--child-form"))
        return child_form();
    if (argc == 2 && !strcmp(argv[1], "--script-links"))
        return script_links();
    if (argc == 2 && !strcmp(argv[1], "--tree-wide"))
        return tree_shape(false);
    if (argc == 2 && !strcmp(argv[1], "--tree-deep"))
        return tree_shape(true);
    if (argc == 2 && !strcmp(argv[1], "--keyboard"))
        return keyboard();
#endif
    if (argc == 2 && !strcmp(argv[1], "--snapshot"))
        return snapshot_document();
    if (argc == 2 && !strcmp(argv[1], "--opaque"))
        return opaque_document();
    if (argc == 2 && !strcmp(argv[1], "--scripts"))
        return document_scripts();
    if (argc == 2 && !strcmp(argv[1], "--frame"))
        return incomplete_document(true);
    if (argc == 2 && !strcmp(argv[1], "--missing-image"))
        return incomplete_document(false);
    if (argc == 2 && !strcmp(argv[1], "--without-page-tables")) {
        CHECK(!getenv("MANGANESE_PAGE_TABLES"));
        CHECK(lb_initialize() == 1);
        return 0;
    }
    CHECK(argc == 1);
    CHECK(lb_initialize() == 0);
    char const* markers = getenv("LIBGC_MARKER_THREADS");
    CHECK(markers && !strcmp(markers, "1"));
    char const* style_threads = getenv("LIBWEB_STYLE_THREADS");
    CHECK(style_threads && !strcmp(style_threads, "1"));
    char const* js_jit = getenv("LIBJS_JIT");
    char const* wasm_jit = getenv("LIBWASM_JIT");
    CHECK(js_jit && !strcmp(js_jit, "off"));
    CHECK(wasm_jit && !strcmp(wasm_jit, "off"));
    CHECK(!lb_install_services(NULL));
    CHECK(lb_install_services(service));
    CHECK(!lb_install_services(service));
    CHECK(!lb_install_resources(NULL));
    CHECK(lb_install_resources(fetch));
    CHECK(!lb_install_resources(fetch));
    CHECK(lb_address(INPUT("http://127.0.0.1:8080/start")) == 0);
    struct lb_page* page = lb_open(INPUT("<!doctype html><script>let state = document.readyState, count = 0;"
        "document.addEventListener('DOMContentLoaded', () => state += document.readyState);"
        "window.addEventListener('load', () => state += document.readyState);</script>"
        "<link rel=stylesheet href=test.css><div id=sheet></div><script src=test.js></script>"
        "<link rel=stylesheet href='style.css?v=a%2Fb&amp;v=x+y'><script src='app.js?build'></script>"
        "<script>let observedWidth=String(resourceWidth)</script>"));
    CHECK(page);
    uint64_t serial;
    uint32_t destination;
    uint8_t result[128];
    size_t size;
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &size) == 0 && !serial);
    CHECK(resources == 2);
    CHECK(versioned_assets == 2);
    CHECK(lb_eval(page, INPUT("String(resourceHeight)"), result, sizeof(result), &size) == 0);
    CHECK(size == 2 && !memcmp(result, "23", size));
    CHECK(lb_eval(page, INPUT("observedWidth"), result, sizeof(result), &size) == 0);
    CHECK(size == 2 && !memcmp(result, "31", size));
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
    CHECK(lb_inspect(page, INPUT("[true, -1.5, null]"), &index, inspect_array) == 0 && index == 4);
    index = 0;
    CHECK(lb_inspect(page, INPUT("[]"), &index, inspect_array) == 0 && index == 1);
    index = 0;
    CHECK(lb_inspect(page, INPUT("[true,,null]"), &index, inspect_array) == 2 && index == 2);
    index = 0;
    CHECK(lb_inspect(page, INPUT("Object.defineProperty([], '0', {get(){ ++count; return true }})"), &index, inspect_array) == 2 && index == 1);
    index = 0;
    CHECK(lb_inspect(page, INPUT("Object.setPrototypeOf([true,,null], { get 1() { ++count; return -1.5 } })"),
        &index, inspect_array) == 2 && index == 2);
    index = 0;
    CHECK(lb_inspect(page, INPUT("[true, -1.5, ...Array(16381).fill(null)]"), &index, inspect_array) == 0 && index == 16384);
    index = 0;
    CHECK(lb_inspect(page, INPUT("[true, -1.5, ...Array(16382).fill(null)]"), &index, inspect_array) == 2 && !index);
    CHECK(lb_inspect(page, INPUT("new Array(16384)"), &index, inspect_array) == 2 && !index);
    CHECK(lb_inspect(page, INPUT("({get a() { ++count; return 1 }})"), &index, inspect) == 2 && index == 1);
    index = 0;
    CHECK(lb_inspect(page, INPUT("new Proxy({}, {ownKeys() { ++count; return [] }})"), &index, inspect) == 2 && !index);
    CHECK(lb_inspect(page, INPUT("throw 'failure'"), &index, inspect) == 4 && !index);
    CHECK(lb_inspect(page, INPUT("({a:[{b:true}], c:null})"), &index, nested) == 0 && index == 7);
    index = 0;
    CHECK(lb_inspect(page, INPUT("new Map()"), &index, count_fields) == 0 && index == 1);
    index = 0;
    CHECK(lb_inspect(page, INPUT("Object.assign(new Map([['internal', 17]]), {a:[{b:true}], c:null})"),
        &index, nested) == 0 && index == 7);
    index = 0;
    CHECK(lb_inspect(page, INPUT("Object.defineProperty(new Map(), 'x', {enumerable:true, get(){++count}})"),
        &index, count_fields) == 2 && index == 1);
    index = 0;
    CHECK(lb_inspect(page, INPUT("let items = new Map(); items.self = items; items"),
        &index, count_fields) == 2 && index == 1);
    index = 0;
    CHECK(lb_inspect(page, INPUT("new Proxy(new Map(), {ownKeys(){++count; return []}})"),
        &index, count_fields) == 2 && !index);
    index = 0;
    CHECK(lb_inspect(page, INPUT("let part={k:true}; [part,part]"), &index, count_fields) == 0 && index == 7);
    index = 0;
    CHECK(lb_inspect(page, INPUT("let loop=[]; loop.push(loop); loop"), &index, count_fields) == 2 && index == 1);
    index = 0;
    CHECK(lb_inspect(page, INPUT("[{get value(){++count}}]"), &index, count_fields) == 2 && index == 2);
    index = 0;
    CHECK(lb_inspect(page, INPUT("let deep=n=>Array(n).fill(0).reduce(x=>[x],1); deep(63)"), &index, count_fields) == 0 && index == 126);
    index = 0;
    CHECK(lb_inspect(page, INPUT("deep(64)"), &index, count_fields) == 2 && index == 64);
    index = 0;
    CHECK(lb_inspect(page, INPUT("Array(8192).fill(part)"), &index, count_fields) == 2);
    index = 0;
    CHECK(lb_inspect(page, INPUT("({nested:{}})"), &index, count_fields) == 0 && index == 3);
    index = 0;
    CHECK(lb_inspect(page, INPUT("({get nope(){++count}})"), &index, count_fields) == 2 && index == 1);
    CHECK(lb_inspect(page, INPUT("\xff"), &index, inspect) == 1 && index == 1);
    bool observed = false;
    CHECK(lb_inspect(page, INPUT("++count; false"), &observed, stop) == 2 && observed);
    CHECK(lb_eval(page, INPUT("String(count)"), result, sizeof(result), &size) == 0 && size == 1 && *result == '2');
    CHECK(lb_eval(page, INPUT("let s=localStorage; document.cookie + '|' + s.length + '|' + s.key(1)"
        " + '|' + s.getItem('') + '|' + (s.getItem(s.key(0))==='\\ud800')"), result, sizeof(result), &size) == 0);
    CHECK(size == strlen("a=1|1|null|null|true") && !memcmp(result, "a=1|1|null|null|true", size));
    CHECK(lb_eval(page, INPUT("try{s.setItem('a','')}catch(e){e.name}"), result, sizeof(result), &size) == 0);
    CHECK(size == strlen("QuotaExceededError") && !memcmp(result, "QuotaExceededError", size));
    CHECK(lb_eval(page, INPUT("try{document.cookie='x=1'}catch(e){e.name}"), result, sizeof(result), &size) == 0);
    CHECK(size == strlen("RangeError") && !memcmp(result, "RangeError", size));
    CHECK(lb_eval(page, INPUT("String(s.missing === undefined && Object.keys(s)[0] === '\\ud800')"), result, sizeof(result), &size) == 0);
    CHECK(size == 4 && !memcmp(result, "true", size));
    CHECK(lb_eval(page, INPUT("let tabArea=sessionStorage; [tabArea.length,tabArea.q,Object.keys(tabArea)].join()"),
        result, sizeof(result), &size) == 0);
    CHECK(size == 5 && !memcmp(result, "1,q,q", size));
    deny = true;
    CHECK(lb_eval(page, INPUT("try{tabArea.q}catch(e){e.name}"), result, sizeof(result), &size) == 0);
    CHECK(size == strlen("SecurityError") && !memcmp(result, "SecurityError", size));
    CHECK(lb_eval(page, INPUT("try{s.length}catch(e){e.name}"), result, sizeof(result), &size) == 0);
    CHECK(size == strlen("SecurityError") && !memcmp(result, "SecurityError", size));
    CHECK(lb_eval(page, INPUT("try{s.missing}catch(e){e.name}"), result, sizeof(result), &size) == 0);
    CHECK(size == strlen("SecurityError") && !memcmp(result, "SecurityError", size));
    CHECK(lb_eval(page, INPUT("try{Object.keys(s)}catch(e){e.name}"), result, sizeof(result), &size) == 0);
    CHECK(size == strlen("SecurityError") && !memcmp(result, "SecurityError", size));
    struct lb_metrics metrics;
    CHECK(lb_viewport(page, 0, 1, &metrics) == 1 && lb_viewport(page, 2048, 2048, &metrics) == 1);
    CHECK(lb_viewport(page, 480, 300, &metrics) == 0);
    CHECK(metrics.client_width == 480 && metrics.client_height == 300 && !metrics.x && !metrics.y);
    CHECK(lb_render(page, result, sizeof(result), &size) == 3 && size == 480 * 300 * 4);
    CHECK(lb_mouse(page, 480, 1, LB_MOUSE_MOVE, 0, NULL) == 1);
    CHECK(lb_eval(page, INPUT("document.body.style.height='720px'"), result, sizeof(result), &size) == 0);
    CHECK(lb_viewport(page, 800, 600, &metrics) == 0);
    CHECK(metrics.client_width == 785 && metrics.content_width == 785 && metrics.content_height >= 720);
    CHECK(lb_eval(page, INPUT("let math=document.createElementNS('http://www.w3.org/1998/Math/MathML','math');"
        "document.body.append(math);getComputedStyle(math).fontFamily"), result, sizeof(result), &size) == 0);
    CHECK(size == 4 && !memcmp(result, "math", size));
#ifdef LB_MANUAL_TICK
    static uint8_t markup[1 << 20];
    CHECK(lb_eval(page, INPUT("let embedded=document.createElement('iframe');embedded.srcdoc='example';"
        "document.body.appendChild(embedded);embedded.contentDocument.URL"), result, sizeof(result), &size) == 0);
    CHECK(size == strlen("about:blank") && !memcmp(result, "about:blank", size));
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &size) == 0 && !serial);
    CHECK(lb_eval(page, INPUT("embedded.contentDocument.body.textContent+'|'+embedded.contentDocument.URL"),
        result, sizeof(result), &size) == 0);
    CHECK(size == strlen("example|about:srcdoc") && !memcmp(result, "example|about:srcdoc", size));
    CHECK(lb_eval(page, INPUT("embedded.remove();let queried=document.createElement('iframe');"
        "queried.src='/child?k=a%2Fb&k=x+y';document.body.appendChild(queried);'added'"), result, sizeof(result), &size) == 0);
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &size) == 0 && !serial);
    CHECK(resources == 3);
    CHECK(lb_eval(page, INPUT("queried.contentDocument.body.textContent+'|'+queried.contentWindow.location.search"),
        result, sizeof(result), &size) == 0);
    static const char expected[] = "child response|?k=a%2Fb&k=x+y";
    CHECK(size == sizeof(expected) - 1 && !memcmp(result, expected, size));
    CHECK(lb_eval(page, INPUT("queried.remove();let child=document.createElement('iframe');document.body.appendChild(child);"
        "child.contentDocument.open();child.contentDocument.close();String(history.length)"), result, sizeof(result), &size) == 0);
    CHECK(size == 1 && *result == '1');
    CHECK(lb_serialize(page, markup, sizeof(markup), &size) == 0 && size > 0);
    CHECK(lb_eval(page, INPUT("child.contentWindow.history.pushState(27,'');'requested'"), result, sizeof(result), &size) == 0);
    CHECK(size == 9 && !memcmp(result, "requested", size));
    CHECK(lb_serialize(page, markup, sizeof(markup), &size) == 2 && !size);
#endif
    lb_close(page);
    puts("PASS navigation");
    return 0;
}
