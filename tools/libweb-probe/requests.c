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

#ifdef LB_MANUAL_TICK
static bool input_id(void* context, const struct lb_node* node)
{
    if (node->type == 1 && node->name.length == 5 && !memcmp(node->name.data, "input", 5))
        *(int64_t*)context = node->id;
    return true;
}

static unsigned observed_images;
static unsigned decoded_images;
static bool received_jpeg;
static bool received_webp;
static bool requested_background;
static const uint8_t short_webp[] = "RIFF\x04\0\0\0WEBP";
static const uint8_t short_jpeg[] = { 0xff, 0xd8, 0xff, 0xe0 };
static unsigned cors_requests;
static bool refused_https;
static bool refused_http;
static const char https_image[] = "https://outside.example.invalid/image.png?q=1";
static char http_image[4097];

static uint32_t verified_asset(uint32_t kind, const uint8_t* path, size_t size, void* context, lb_resource_sink emit)
{
    if (kind == LB_CORS_STYLE || kind == LB_CORS_SCRIPT) {
        ++cors_requests;
        static const char style[] = "https://assets.test/main.css?theme=a";
        static const char script[] = "https://assets.test/site.js?v=4";
        if (kind == LB_CORS_STYLE && size == sizeof(style) - 1 && !memcmp(path, style, size))
            return emit(context, INPUT("html { color: rgb(1, 2, 3) }")) ? cors_requests : 0;
        if (kind == LB_CORS_SCRIPT && size == sizeof(script) - 1 && !memcmp(path, script, size))
            return emit(context, INPUT("document.title += ' loaded'")) ? cors_requests : 0;
        return 0;
    }
    return 0;
}
#endif

static uint32_t reject_resource(uint32_t kind, const uint8_t* path, size_t size, void* context, lb_resource_sink emit)
{
#ifdef LB_MANUAL_TICK
    if (kind == LB_IMAGE) {
        ++observed_images;
        if (size == sizeof("/background") - 1 && !memcmp(path, "/background", size)) {
            requested_background = true;
            return 0;
        }
        if (size == sizeof("/short") - 1 && !memcmp(path, "/short", size))
            return emit(context, short_jpeg, sizeof(short_jpeg)) ? 1 : 0;
        if (size == sizeof("/webp") - 1 && !memcmp(path, "/webp", size))
            return emit(context, short_webp, sizeof(short_webp) - 1) ? 1 : 0;
        if (size == sizeof("/gif") - 1 && !memcmp(path, "/gif", size))
            return emit(context, INPUT("GIF89a")) ? 1 : 0;
        if (size == sizeof("/bmp") - 1 && !memcmp(path, "/bmp", size))
            return emit(context, INPUT("BM")) ? 1 : 0;
        if (size == sizeof("/ico") - 1 && !memcmp(path, "/ico", size))
            return emit(context, INPUT("\0\0\1\0")) ? 1 : 0;
        if (size == sizeof("/jxl") - 1 && !memcmp(path, "/jxl", size))
            return emit(context, INPUT("\xff\x0a")) ? 1 : 0;
        if (size == sizeof("/unknown") - 1 && !memcmp(path, "/unknown", size))
            return emit(context, INPUT("not an image")) ? 2 : 0;
        if (!emit(context, INPUT("not an image"))) {
            if (size == sizeof(https_image) - 1 && !memcmp(path, https_image, size))
                refused_https = true;
            if (size == sizeof(http_image) - 1 && !memcmp(path, http_image, size))
                refused_http = true;
        }
    }
#else
    (void)kind;
    (void)path;
    (void)size;
    (void)context;
    (void)emit;
#endif
    return 0;
}

#ifdef LB_MANUAL_TICK
static int reject_image(const uint8_t* bytes, size_t size, uint32_t* width, uint32_t* height)
{
    ++decoded_images;
    received_webp |= size == sizeof(short_webp) - 1 && !memcmp(bytes, short_webp, size);
    received_jpeg |= size == sizeof(short_jpeg) && !memcmp(bytes, short_jpeg, size);
    (void)width;
    (void)height;
    return -1;
}

static int reject_pixels(size_t size)
{
    (void)size;
    return -1;
}

static bool reject_encode(const uint8_t* pixels, uint32_t width, uint32_t height, uint8_t quality, void* context, lb_resource_sink emit)
{
    (void)pixels;
    (void)width;
    (void)height;
    (void)quality;
    (void)context;
    (void)emit;
    return false;
}
#endif

static int overlap(bool named)
{
    uint8_t result[4096];
    uint64_t ids[4], serial;
    uint32_t destination = UINT32_MAX;
    size_t n;
    int active;
    CHECK(lb_initialize() == 0 && lb_install_resources(reject_resource));
#ifdef LB_MANUAL_TICK
    CHECK(!lb_install_image_decoder(NULL));
    CHECK(!lb_install_canvas_codecs(NULL, reject_encode, reject_encode));
    CHECK(!lb_install_canvas_codecs(reject_pixels, NULL, reject_encode));
    CHECK(!lb_install_canvas_codecs(reject_pixels, reject_encode, NULL));
    if (!named) {
        CHECK(lb_install_canvas_codecs(reject_pixels, reject_encode, reject_encode));
        CHECK(!lb_install_canvas_codecs(reject_pixels, reject_encode, reject_encode));
        CHECK(lb_install_image_decoder(reject_image));
        CHECK(!lb_install_image_decoder(reject_image));
    }
#endif
    if (named) {
        CHECK(lb_address(INPUT("http://localhost.invalid:8000/menu")) == 1);
        CHECK(lb_address(INPUT("http://localhost.:8000/menu")) == 1);
        CHECK(lb_address(INPUT("http://other.localhost:8000/menu")) == 1);
        CHECK(lb_address(INPUT("http://user@localhost:8000/menu")) == 1);
        CHECK(lb_address(INPUT("https://localhost:8000/menu")) == 1);
        CHECK(lb_address(INPUT("http://localhost:8000/menu")) == 0);
#ifdef LB_MANUAL_TICK
        CHECK(!lb_install_canvas_codecs(reject_pixels, reject_encode, reject_encode));
        CHECK(!lb_install_image_decoder(reject_image));
#endif
    } else {
        CHECK(lb_address(INPUT("http://127.0.0.1:8000/menu")) == 0);
    }
#ifdef LB_MANUAL_TICK
    static const char prefix[] = "http://127.0.0.1:8001/";
    memcpy(http_image, prefix, sizeof(prefix) - 1);
    memset(http_image + sizeof(prefix) - 1, 'x', sizeof(http_image) - sizeof(prefix));
    char markup[2 * sizeof(http_image) + 512];
    int length = snprintf(markup, sizeof(markup), "<!doctype html><p style='background-image:url(/background)'>orders</p>"
        "<img src='%s#section'><img src='%s'><img src='%sy'>"
        "<img src='https://user@outside.example.invalid/private.png'>"
        "<img src='/short'><img src='/webp'><img src='/unknown'>"
        "<img src='/gif'><img src='/bmp'><img src='/ico'><img src='/jxl'>", https_image, http_image, http_image);
    CHECK(length > 0 && (size_t)length < sizeof(markup));
    struct lb_page* page = lb_open((const uint8_t*)markup, (size_t)length);
    CHECK(page && observed_images == 10 && requested_background && refused_http && refused_https);
    EVAL("String(document.images.length===11 && Array.from(document.images).every(i=>i.complete && !i.naturalWidth))", "true");
    CHECK(named ? !decoded_images : decoded_images == 6 && received_jpeg && received_webp);
#else
    struct lb_page* page = lb_open(INPUT("<!doctype html><p>orders</p>"));
    CHECK(page);
#endif
    EVAL("let replies = [], transfers = [];"
        "function start(i, url, method = 'GET') {"
        "  const req = transfers[i] = new XMLHttpRequest();"
        "  req.open(method, url);"
        "  req.onerror = () => replies.push(i + ':error');"
        "  req.onabort = () => replies.push(i + ':abort');"
        "  req.onload = () => { replies.push(i + ':' + req.responseText);"
        "    if (i === 2) start(5, '/api/reload?item=tea'); };"
        "  req.send();"
        "}"
        "for (let i=0; i<4; i++) start(i, '/api/items/' + i);"
        "for (let i=20; i<22; i++) start(i, '/queued/' + i); 'sent'", "sent");
    CHECK(lb_take_request(page, &destination, &serial, result, 1, &n) == 3 && !serial && n == 12);
    CHECK(destination == UINT32_MAX);
    for (unsigned i = 0; i < 4; ++i) {
        CHECK(lb_take_request(page, &destination, &ids[i], result, sizeof(result), &n) == 0);
        CHECK(destination == LB_REQUEST_FETCH && ids[i] && (!i || ids[i] > ids[i-1]));
        CHECK(n == 12 && !memcmp(result, "/api/items/", 11) && result[11] == '0' + i);
    }
    EVAL("fetch('/queued/22').then(r=>r.text()).then(t=>replies.push('22:'+t));"
        "start(23, '/queued/23'); start(4, '/api/items/4'); 'sent'", "sent");
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && !serial && !n);
    EVAL("replies.join()", "4:error");
    EVAL("transfers[0].addEventListener('abort', () => start(13, '/replacement'));"
        "transfers[0].abort(); replies.join()", "4:error,0:abort");
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && !serial && !n);
    EVAL("replies.pop()", "13:error");
    EVAL("transfers[21].abort(); transfers[23].abort(); replies.splice(-2).join()", "21:abort,23:abort");
    CHECK(lb_check_request(page, ids[0], &active) == 0 && !active);
    CHECK(lb_check_request(page, ids[1], &active) == 0 && active);
    CHECK(lb_response(page, ids[2], 200, LB_RESPONSE_TEXT, INPUT("tea")) == 0);
    CHECK(lb_response(page, ids[2], 200, LB_RESPONSE_TEXT, INPUT("duplicate")) == 1);
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && serial > ids[3]);
    CHECK(n == strlen("/queued/20") && !memcmp(result, "/queued/20", n));
    uint64_t waiting;
    CHECK(lb_take_request(page, &destination, &waiting, result, sizeof(result), &n) == 0 && !waiting && !n);
    CHECK(lb_network_error(page, serial) == 0);
    CHECK(lb_take_request(page, &destination, &waiting, result, sizeof(result), &n) == 0 && waiting > serial);
    CHECK(n == strlen("/queued/22") && !memcmp(result, "/queued/22", n));
    CHECK(lb_response(page, waiting, 200, LB_RESPONSE_TEXT, INPUT("queued")) == 0);
    EVAL("replies.splice(-2).join()", "20:error,22:queued");
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && serial > waiting);
    CHECK(n == strlen("/api/reload?item=tea") && !memcmp(result, "/api/reload?item=tea", n));
    CHECK(lb_response(page, ids[0], 200, LB_RESPONSE_TEXT, INPUT("stale")) == 0);
    CHECK(lb_network_error(page, ids[0]) == 1);
    CHECK(lb_network_error(page, ids[3]) == 0);
    CHECK(lb_response(page, serial, 200, LB_RESPONSE_TEXT, INPUT("fresh")) == 0);
    CHECK(lb_response(page, ids[1], 200, LB_RESPONSE_TEXT, INPUT("last")) == 0);
    EVAL("replies.join()", "4:error,0:abort,2:tea,3:error,5:fresh,1:last");

#ifdef LB_MANUAL_TICK
    EVAL("let control=document.createElement('input'), changes=[];document.body.append(control);"
        "control.oninput=e=>changes.push(e.type+':'+e.isTrusted);"
        "control.onchange=e=>changes.push(e.type+':'+e.isTrusted);'ready'", "ready");
    int64_t file_node = 0;
    CHECK(lb_snapshot(page, &file_node, input_id) == 0 && file_node);
    const struct lb_span filename = { INPUT("orders.bin") };
    const struct lb_span contents = { INPUT("\x00\xff\x01") };
    CHECK(lb_select_file(page, file_node, filename, contents) == 2);
    EVAL("control.type='file'; document.body.prepend(document.createElement('input')); 'moved'", "moved");
    CHECK(lb_select_file(page, file_node, filename, contents) == 0);
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && !serial);
    EVAL("[control.files[0].name,control.files[0].size,...changes].join()", "orders.bin,3,input:true,change:true");
    EVAL("control.remove(); 'detached'", "detached");
    CHECK(lb_select_file(page, file_node, filename, contents) == 2);

    EVAL("replies=[]; start(7, '/orders', 'POST'); 'sent'", "sent");
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && serial && destination == LB_REQUEST_POST);
    CHECK(n == 7 && !memcmp(result, "/orders", 7));
    uint8_t content;
    struct lb_span upload;
    CHECK(lb_post_body(page, serial, &content, &upload) && content == LB_UNTYPED && !upload.length);
    CHECK(lb_response(page, serial, 201, LB_RESPONSE_LOCATION, INPUT("/confirm")) == 1);
    CHECK(lb_response(page, serial, 307, LB_RESPONSE_LOCATION, INPUT("//other")) == 1);
    CHECK(lb_response(page, serial, 307, LB_RESPONSE_LOCATION, INPUT("/confirm")) == 0);
    CHECK(!lb_post_body(page, serial, &content, &upload));
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && destination == LB_REQUEST_POST);
    CHECK(n == 8 && !memcmp(result, "/confirm", 8));
    CHECK(lb_post_body(page, serial, &content, &upload) && content == LB_UNTYPED && !upload.length);
    CHECK(lb_response(page, serial, 201, LB_RESPONSE_TEXT, INPUT("created")) == 0);
    CHECK(!lb_post_body(page, serial, &content, &upload));
    EVAL("replies.join()", "7:created");
#else
    EVAL("replies=[]; start(7, '/orders', 'POST'); 'sent'", "sent");
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && !serial);
    EVAL("replies.join()", "7:error");
#endif
    EVAL("replies=[]; start(6, '/api//path'); start(7, '/orders', 'PUT');"
        "start(8, 'http://127.0.0.1:8001/api/items'); start(9, '/' + 'x'.repeat(4096)); 'sent'", "sent");
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && !serial);
    EVAL("replies.sort().join()", "6:error,7:error,8:error,9:error");
    if (named) {
        EVAL("location.origin", "http://localhost:8000");
        EVAL("replies=[]; start(14, 'http://127.0.0.1:8000/api'); start(15, 'http://localhost:8001/api'); 'sent'", "sent");
        CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && !serial);
        EVAL("replies.sort().join()", "14:error,15:error");
    }
    EVAL("start(10, '/' + 'x'.repeat(4095)); 'sent'", "sent");
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && serial && n == 4096);
    CHECK(lb_network_error(page, serial) == 0);
    EVAL("replies.pop()", "10:error");
    EVAL("replies=[]; start(11, '/?' + 'x'.repeat(4095)); 'sent'", "sent");
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && !serial);
    EVAL("replies.join()", "11:error");
    EVAL("start(12, '/?' + 'x'.repeat(4094)); 'sent'", "sent");
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && serial && n == 4096);
    EVAL("transfers[12].abort(); replies.join()", "11:error,12:abort");
    uint64_t empty;
    CHECK(lb_take_request(page, &destination, &empty, result, sizeof(result), &n) == 0 && !empty && !n);
    CHECK(lb_check_request(page, serial, &active) == 0 && !active);
    CHECK(lb_network_error(page, serial) == 0);
    CHECK(lb_check_request(page, serial, &active) == 1);
    CHECK(lb_network_error(page, serial) == 1);
    EVAL("replies.join()", "11:error,12:abort");
    EVAL("var link = document.createElement('link'); link.rel='stylesheet'; link.href='/app.css?v=1';"
        "document.head.append(link); 'style'", "style");
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && serial);
    CHECK(destination == LB_REQUEST_STYLE && n == 12 && !memcmp(result, "/app.css?v=1", n));
    CHECK(lb_response(page, serial, 200, LB_RESPONSE_WASM, INPUT("body{}")) == 1);
    CHECK(lb_response(page, serial, 404, LB_RESPONSE_TEXT, INPUT("body{}")) == 1);
    CHECK(lb_response(page, serial, 203, LB_RESPONSE_TEXT, INPUT("p { color: red }")) == 0);
    EVAL("link.sheet.cssRules[0].selectorText", "p");
    EVAL("var script = document.createElement('script'); script.src='/app.js';"
        "document.head.append(script); 'script'", "script");
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && serial);
    CHECK(destination == LB_REQUEST_SCRIPT && n == 7 && !memcmp(result, "/app.js", n));
    CHECK(lb_response(page, serial, 206, LB_RESPONSE_TEXT, INPUT("window.ran=1")) == 1);
    CHECK(lb_response(page, serial, 299, LB_RESPONSE_TEXT, INPUT("window.ran='loaded'")) == 0);
    EVAL("ran", "loaded");
    destination = UINT32_MAX;
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && !serial && !n);
    CHECK(destination == UINT32_MAX);
#ifdef LB_MANUAL_TICK
    uint32_t mode;
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_NONE && !n);
    EVAL("location.replace('/done?q=1'); 'sent'", "sent");
    CHECK(lb_take_navigation(page, &mode, result, 2, &n) == 3 && mode == LB_NAVIGATION_NONE && n == 9);
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_REPLACE);
    CHECK(n == 9 && !memcmp(result, "/done?q=1", n));
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_NONE && !n);
    EVAL("location.replace('/stale'); location.assign('/more'); 'sent'", "sent");
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_PUSH);
    CHECK(n == 5 && !memcmp(result, "/more", n));
    EVAL("location.assign('/path?q=//'); 'sent'", "sent");
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_PUSH);
    CHECK(n == 10 && !memcmp(result, "/path?q=//", n));
    EVAL("location.assign('/path//other'); 'blocked'", "blocked");
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_NONE && !n);
    EVAL("location.replace('http://example.org/other'); 'blocked'", "blocked");
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_NONE && !n);
    EVAL("location.replace('http://127.0.0.1:8001/other'); 'sent'", "sent");
    static const char replacement[] = "http://127.0.0.1:8001/other";
    CHECK(lb_take_navigation(page, &mode, result, 2, &n) == 3 && mode == LB_NAVIGATION_NONE && n == sizeof(replacement) - 1);
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_URL_REPLACE);
    CHECK(n == sizeof(replacement) - 1 && !memcmp(result, replacement, n));
    EVAL("location.assign(location.origin + '/next?q=1'); 'sent'", "sent");
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_PUSH);
    CHECK(n == 9 && !memcmp(result, "/next?q=1", n));
    if (named)
        EVAL("location.assign('http://127.0.0.1:8000/next?q=1'); 'sent'", "sent");
    else
        EVAL("location.assign('http://localhost:8000/next?q=1'); 'sent'", "sent");
    const char* next = named ? "http://127.0.0.1:8000/next?q=1" : "http://localhost:8000/next?q=1";
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_URL_PUSH);
    CHECK(n == strlen(next) && !memcmp(result, next, n));
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_NONE && !n);
#endif
    lb_close(page);
    puts("PASS overlapping GETs");
    return 0;
}

#ifdef LB_MANUAL_TICK
static int relayed_http(void)
{
    uint8_t result[1024];
    size_t n;
    uint64_t serial;
    uint32_t destination;
    CHECK(lb_initialize() == 0);
    CHECK(lb_relayed_address(INPUT("http://100.96.0.1:8080/menu")) == 1);
    CHECK(lb_install_resources(reject_resource));
    CHECK(lb_address(INPUT("http://100.96.0.1:8080/menu")) == 1);
    CHECK(lb_relayed_address(INPUT("about:blank")) == 1);
    CHECK(lb_relayed_address(INPUT("https://100.96.0.1/menu")) == 1);
    CHECK(lb_relayed_address(INPUT("http://user@100.96.0.1/menu")) == 1);
    CHECK(lb_relayed_address(INPUT("http://100.96.0.1:80/menu")) == 1);
    CHECK(lb_relayed_address(INPUT("http://100.96.0.1:8080/menu")) == 0);
    CHECK(lb_relayed_address(INPUT("http://other.test/")) == 1);
    struct lb_page* page = lb_open(INPUT("<!doctype html><title>Menu</title>"));
    CHECK(page);
    EVAL("location.origin + ':' + isSecureContext", "http://100.96.0.1:8080:false");
    EVAL("let answer = ''; fetch('/order').then(r=>r.text()).then(t=>answer=t);'sent'", "sent");
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && serial);
    CHECK(n == 6 && !memcmp(result, "/order", n));
    CHECK(lb_response(page, serial, 200, LB_RESPONSE_TEXT, INPUT("saved")) == 0);
    EVAL("answer", "saved");
    EVAL("fetch('http://127.0.0.1:8080/order').catch(()=>answer='blocked');'sent'", "sent");
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && !serial);
    EVAL("answer", "blocked");
    lb_close(page);
    puts("PASS relayed HTTP document");
    return 0;
}

static int https(void)
{
    uint8_t result[1024], content;
    size_t n;
    uint64_t serial;
    uint32_t destination;
    struct lb_span upload;
    CHECK(lb_initialize() == 0);
    CHECK(lb_https_address(INPUT("https://verified.https.test/menu")) == 1);
    CHECK(!lb_install_recorded_assets(verified_asset));
    CHECK(lb_install_resources(reject_resource));
    CHECK(!lb_install_recorded_assets(NULL));
    CHECK(lb_install_recorded_assets(verified_asset));
    CHECK(!lb_install_recorded_assets(verified_asset));
    CHECK(lb_https_address(INPUT("http://127.0.0.1/menu")) == 1);
    CHECK(lb_https_address(INPUT("https://user@verified.https.test/menu")) == 1);
    CHECK(lb_https_address(INPUT("https://verified.https.test:443/menu")) == 1);
    CHECK(lb_https_address(INPUT("https://verified.https.test/menu")) == 0);
    CHECK(lb_https_address(INPUT("https://other.test/menu")) == 1);
    struct lb_page* page = lb_open(INPUT("<!doctype html><title>Orders</title>"
        "<link crossorigin=anonymous rel=stylesheet href='https://assets.test/main.css?theme=a'>"
        "<script crossorigin=anonymous src='https://assets.test/site.js?v=4#unused'></script>"
        "<script crossorigin=use-credentials src='https://assets.test/private.js'></script>"
        "<script src='https://assets.test/opaque.js'></script>"
        "<script crossorigin=anonymous src='https://assets.test:8443/port.js'></script>"));
    CHECK(page && cors_requests == 2);
    EVAL("document.title + ':' + getComputedStyle(document.documentElement).color", "Orders loaded:rgb(1, 2, 3)");
    EVAL("location.origin + ':' + isSecureContext", "https://verified.https.test:true");
    EVAL("let answer='';fetch('/order',{method:'POST',body:'tea'}).then(r=>r.text()).then(t=>answer=t);'sent'", "sent");
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && serial && destination == LB_REQUEST_POST);
    CHECK(n == 6 && !memcmp(result, "/order", n));
    CHECK(lb_post_body(page, serial, &content, &upload) && content == LB_TEXT_UTF8 && upload.length == 3
        && !memcmp(upload.data, "tea", 3));
    CHECK(lb_response(page, serial, 201, LB_RESPONSE_TEXT, INPUT("confirmed")) == 0);
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && !serial);
    EVAL("answer", "confirmed");
    EVAL("fetch('https://other.test/order',{method:'POST',body:'tea'}).catch(()=>answer='blocked');'sent'", "sent");
    CHECK(lb_take_request(page, &destination, &serial, result, sizeof(result), &n) == 0 && !serial);
    EVAL("answer", "blocked");
    uint32_t mode;
    EVAL("location.assign('http://127.0.0.1/menu'); 'blocked'", "blocked");
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_NONE && !n);
    EVAL("location.replace('https://localhost/other'); 'blocked'", "blocked");
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_NONE && !n);
    EVAL("location.assign('/receipt?q=1'); 'sent'", "sent");
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_PUSH);
    CHECK(n == 12 && !memcmp(result, "/receipt?q=1", n));
    EVAL("location.replace('/paid'); 'sent'", "sent");
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_REPLACE);
    CHECK(n == 5 && !memcmp(result, "/paid", n));
    lb_close(page);
    puts("PASS HTTPS document");
    return 0;
}

static int activated_navigation(void)
{
    uint8_t result[1024];
    size_t n;
    uint32_t mode;
    CHECK(lb_initialize() == 0);
    CHECK(lb_install_resources(reject_resource));
    CHECK(lb_https_address(INPUT("https://shop.test/menu")) == 0);
    struct lb_page* page = lb_open(INPUT("<!doctype html><style>body{margin:0}a,button{display:block;width:200px;height:70px}</style>"
        "<a href='/details'>Details</a><form action='/pay?stale' method=get>"
        "<input type=hidden name=item value='iced tea'><button name=go value=1>Buy</button></form>"));
    CHECK(page);
    EVAL("let clicked = false; document.onclick = e => clicked = e.isTrusted; 'ready'", "ready");
    CHECK(lb_mouse(page, 35, 24, LB_MOUSE_PRESS, 1, NULL) == 0);
    CHECK(lb_mouse(page, 35, 24, LB_MOUSE_RELEASE, 0, NULL) == 0);
    EVAL("String(clicked)", "true");
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_PUSH);
    CHECK(n == 8 && !memcmp(result, "/details", n));
    CHECK(lb_mouse(page, 35, 94, LB_MOUSE_PRESS, 1, NULL) == 0);
    CHECK(lb_mouse(page, 35, 94, LB_MOUSE_RELEASE, 0, NULL) == 0);
    EVAL("document.forms.length + ''", "1");
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_PUSH);
    static const char target[] = "/pay?item=iced+tea&go=1";
    CHECK(n == sizeof(target) - 1 && !memcmp(result, target, n));
    EVAL("document.forms[0].method='post'; document.forms[0].requestSubmit(); 'post'", "post");
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_NONE && !n);
    EVAL("window.onbeforeunload = e => e.preventDefault(); location.assign('/leave'); 'stay'", "stay");
    CHECK(lb_take_navigation(page, &mode, result, sizeof(result), &n) == 0 && mode == LB_NAVIGATION_NONE && !n);
    lb_close(page);
    puts("PASS activated link, GET form and navigation refusals");
    return 0;
}

static int https_receipt(bool other_origin)
{
    uint8_t result[1024];
    size_t n;
    CHECK(lb_initialize() == 0);
    CHECK(lb_install_resources(reject_resource));
    struct lb_span source = { INPUT("https://shop.test:8443/menu?order=tea") };
    if (other_origin) {
        CHECK(lb_address_with_referrer(INPUT("https://shop.test/receipt"), source) == 1);
        puts("PASS HTTPS refused a different referrer origin");
        return 0;
    }
    CHECK(lb_address_with_referrer(INPUT("https://shop.test:8443/receipt"), source) == 0);
    struct lb_page* page = lb_open(INPUT("<!doctype html><script>document.title=document.referrer</script>"));
    CHECK(page);
    EVAL("document.title + ':' + isSecureContext", "https://shop.test:8443/menu?order=tea:true");
    lb_close(page);
    puts("PASS HTTPS receipt");
    return 0;
}
#endif

int main(int argc, char** argv)
{
#ifdef LB_MANUAL_TICK
    if (argc == 2 && !strcmp(argv[1], "--relayed-http"))
        return relayed_http();
    if (argc == 2 && !strcmp(argv[1], "--https"))
        return https();
    if (argc == 2 && !strcmp(argv[1], "--activated"))
        return activated_navigation();
    if (argc == 2 && !strcmp(argv[1], "--https-receipt"))
        return https_receipt(false);
    if (argc == 2 && !strcmp(argv[1], "--https-refused"))
        return https_receipt(true);
#endif
    if (argc == 2 && !strcmp(argv[1], "--overlap"))
        return overlap(false);
    if (argc == 2 && !strcmp(argv[1], "--localhost"))
        return overlap(true);
    CHECK(argc == 1);
    uint8_t result[512];
    size_t n;
    uint64_t id, other;
    uint32_t destination;
    int active;
    setbuf(stdout, NULL);
    CHECK(lb_initialize() == 0);
    puts("initialized");
    struct lb_span agent = { INPUT("Browser/1") };
    struct lb_span platform = { INPUT("Linux x86_64") };
    struct lb_span languages[] = { { INPUT("fr-CA") }, { INPUT("en") } };
    CHECK(lb_identity(agent, platform, languages, 0) == 1);
    struct lb_span invalid = { INPUT("\xff") };
    CHECK(lb_identity(agent, invalid, languages, 2) == 1);
#ifndef LB_MANUAL_TICK
    CHECK(lb_identity(agent, agent, languages, 2) == 1);
#endif
    CHECK(lb_identity(agent, platform, languages, 2) == 0);
    CHECK(lb_address(INPUT("https://127.0.0.1:8000/")) == 1);
    CHECK(lb_address(INPUT("http://127.0.0.1@example.org/")) == 1);
    CHECK(lb_address(INPUT("http://user@127.0.0.1/")) == 1);
    CHECK(lb_address(INPUT("http://127.1:8000/")) == 1);
    CHECK(lb_address(INPUT("http://127.0.0.1:8000/menu")) == 0);
    CHECK(lb_address(INPUT("http://127.0.0.1:8000/")) == 1);
#ifdef LB_MANUAL_TICK
    struct lb_span us = { INPUT("en-US") };
    struct lb_span utc = { INPUT("UTC") };
    struct lb_span pacific = { INPUT("America/Los_Angeles") };
    CHECK(lb_emulate(2048, 1024, us, utc) == 0);
    CHECK(lb_emulate(2049, 1024, us, utc) == 1);
    CHECK(lb_emulate(1920, 947, us, utc) == 0);
#endif
    struct lb_page* page = lb_open(INPUT("<!doctype html><title>Initial</title><div id=x>start</div>"));
    CHECK(page);
#ifndef LB_MANUAL_TICK
    CHECK(lb_identity(agent, platform, languages, 2) == 1);
#endif
    CHECK(lb_title(page, result, sizeof(result), &n) == 0 && n == 7 && !memcmp(result, "Initial", n));
    EVAL("document.title='updated π'", "updated π");
    CHECK(lb_title(page, result, 3, &n) == 3 && n == 10);
    CHECK(lb_title(page, result, sizeof(result), &n) == 0 && n == 10 && !memcmp(result, "updated π", n));
    EVAL("location.origin + ':' + document.URL", "http://127.0.0.1:8000:http://127.0.0.1:8000/menu");
    EVAL("navigator.userAgent + ':' + navigator.platform + ':' + navigator.languages.join(',')",
        "Browser/1:Linux x86_64:fr-CA,en");
#ifdef LB_MANUAL_TICK
    EVAL("String(navigator.webdriver)", "true");
    EVAL("[innerWidth, innerHeight, new Date(0).getTimezoneOffset()].join(',')", "1920,947,0");
    CHECK(lb_emulate(640, 480, languages[0], pacific) == 0);
    CHECK(lb_emulate(0, 480, us, utc) == 1);
    CHECK(lb_emulate(640, 480, invalid, utc) == 1);
    struct lb_span unknown = { INPUT("Mars/Olympus") };
    CHECK(lb_emulate(800, 600, us, unknown) == 1);
    struct lb_span next_agent = { INPUT("Browser/2") };
    struct lb_span next_platform = { INPUT("MacIntel ★") };
    CHECK(lb_identity(next_agent, next_platform, languages + 1, 1) == 0);
    CHECK(lb_identity(agent, platform, &invalid, 1) == 1);
    EVAL("let opts=Intl.DateTimeFormat().resolvedOptions();"
        "[innerWidth, innerHeight, opts.locale, opts.timeZone, new Date(0).getTimezoneOffset(),"
        "new Date(17000000000).getTimezoneOffset()].join(',')", "640,480,fr-CA,America/Los_Angeles,480,420");
    CHECK(lb_emulate(800, 600, us, utc) == 0);
    EVAL("[innerWidth,innerHeight,Intl.DateTimeFormat().resolvedOptions().locale,new Date(0).getTimezoneOffset()].join(',')",
        "800,600,en-US,0");
    EVAL("navigator.userAgent + ':' + navigator.platform + ':' + navigator.languages.join(',')",
        "Browser/2:MacIntel ★:en");
    CHECK(lb_identity(agent, platform, languages, 2) == 0);
    EVAL("navigator.platform + ':' + navigator.language", "Linux x86_64:fr-CA");
#endif
    EVAL("let target=document.getElementById('x'); let xhr;"
        "function send(path) { xhr=new XMLHttpRequest();"
        "xhr.onload=()=>{target.textContent=xhr.status+':'+xhr.responseText;"
        "queueMicrotask(()=>target.dataset.loaded=xhr.status)};"
        "xhr.onerror=()=>{target.textContent='error:'+xhr.status};"
        "xhr.onabort=()=>{target.textContent='aborted'};"
        "xhr.open('GET',path); xhr.send(); return target.textContent }"
        "send('/next')", "start");
    CHECK(lb_take_request(page, &destination, &id, result, 4, &n) == 3 && n == 5 && !id);
    CHECK(lb_take_request(page, &destination, &id, result, sizeof(result), &n) == 0 && id && n == 5 && !memcmp(result, "/next", n));
    printf("taken=%.*s\n", (int)n, result);
    CHECK(lb_take_request(page, &destination, &other, result, sizeof(result), &n) == 0 && !other && !n);
    CHECK(lb_check_request(page, id, &active) == 0 && active);
    CHECK(lb_network_error(page, id + 1) == 1);
    CHECK(lb_response(page, 0, 200, LB_RESPONSE_TEXT, INPUT("wrong")) == 1);
    CHECK(lb_response(page, id, 199, LB_RESPONSE_TEXT, INPUT("wrong")) == 1);
    CHECK(lb_response(page, id, 204, LB_RESPONSE_TEXT, INPUT("wrong")) == 1);
    CHECK(lb_response(page, id, 600, LB_RESPONSE_TEXT, INPUT("wrong")) == 1);
    CHECK(lb_response(page, id, 200, 2, INPUT("wrong")) == 1);
    CHECK(lb_response(page, id, 304, LB_RESPONSE_WASM, INPUT("wrong")) == 1);
    CHECK(lb_response(page, id, 200, LB_RESPONSE_WASM, NULL, 1) == 1);
    CHECK(lb_response(page, id, 200, LB_RESPONSE_WASM, result, (16u << 20) + 1) == 1);
    CHECK(lb_response(page, id, 200, LB_RESPONSE_TEXT, NULL, 1) == 1);
    CHECK(lb_response(page, id, 200, LB_RESPONSE_TEXT, result, (16u << 20) + 1) == 1);
    CHECK(lb_response(page, id, 200, LB_RESPONSE_TEXT, INPUT("\xed\xa0\x80")) == 1);
    EVAL("target.textContent+':'+xhr.readyState", "start:1");
    CHECK(lb_response(page, id, 200, LB_RESPONSE_TEXT, INPUT("live π")) == 0);
    CHECK(lb_network_error(page, id) == 1);
    CHECK(lb_response(page, id, 200, LB_RESPONSE_TEXT, INPUT("duplicate")) == 1);
    EVAL("target.textContent+':'+xhr.readyState+':'+target.dataset.loaded", "200:live π:4:200");
    CHECK(lb_serialize(page, result, sizeof(result), &n) == 0 && n < sizeof(result));
    result[n] = 0;
    CHECK(strstr((char*)result, ">200:live π</div>"));
    EVAL("let bytes='waiting'; let mod=new XMLHttpRequest(); mod.open('GET','/next');"
        "mod.responseType='arraybuffer'; mod.onload=()=>bytes=mod.getResponseHeader('Content-Type')"
        "+':'+new Uint8Array(mod.response).join(','); mod.send(); bytes", "waiting");
    CHECK(lb_take_request(page, &destination, &other, result, sizeof(result), &n) == 0 && other > id);
    CHECK(lb_response(page, other, 200, LB_RESPONSE_TEXT, INPUT("\0\xff")) == 1);
    CHECK(lb_response(page, other, 200, LB_RESPONSE_WASM, INPUT("\0\xff")) == 0);
    CHECK(lb_response(page, other, 200, LB_RESPONSE_WASM, INPUT("\0\xff")) == 1);
    EVAL("bytes", "application/wasm:0,255");
    EVAL("send('/next')", "200:live π");
    CHECK(lb_take_request(page, &destination, &other, result, sizeof(result), &n) == 0 && other > id);
    CHECK(lb_network_error(page, other) == 0);
    EVAL("target.textContent", "error:0");
    EVAL("send('/next')", "error:0");
    CHECK(lb_take_request(page, &destination, &id, result, sizeof(result), &n) == 0 && id > other);
    EVAL("xhr.abort(); target.textContent", "aborted");
#ifdef LB_MANUAL_TICK
    uint32_t delay = 0;
    CHECK(lb_next_wake(page, &delay) == 0 && delay == 1);
    CHECK(lb_take_request(page, &destination, &other, result, sizeof(result), &n) == 0 && !other && !n);
#endif
    CHECK(lb_check_request(page, id, &active) == 0 && !active);
    CHECK(lb_response(page, id, 200, LB_RESPONSE_TEXT, INPUT("late")) == 0);
    CHECK(lb_check_request(page, id, &active) == 1);
    EVAL("send('/denied')", "aborted");
    CHECK(lb_take_request(page, &destination, &id, result, sizeof(result), &n) == 0 && !id);
    EVAL("target.textContent", "error:0");
    EVAL("target.textContent='pending'; send('/next?other')", "pending");
    CHECK(lb_take_request(page, &destination, &id, result, sizeof(result), &n) == 0 && !id);
    EVAL("target.textContent", "error:0");
    EVAL("target.textContent='pending'; send('http://user@127.0.0.1:8000/next')", "pending");
    CHECK(lb_take_request(page, &destination, &id, result, sizeof(result), &n) == 0 && !id);
    EVAL("target.textContent", "error:0");
    EVAL("target.textContent='pending'; send('http://127.0.0.1:8001/next')", "pending");
    CHECK(lb_take_request(page, &destination, &id, result, sizeof(result), &n) == 0 && !id);
    EVAL("target.textContent", "error:0");
    EVAL("send('/next')", "error:0");
    CHECK(lb_take_request(page, &destination, &id, result, sizeof(result), &n) == 0 && id);
    CHECK(lb_response(page, id, 404, LB_RESPONSE_TEXT, NULL, 0) == 0);
    EVAL("target.textContent", "404:");
    EVAL("send('/stock?item=coffee')", "404:");
    CHECK(lb_take_request(page, &destination, &id, result, sizeof(result), &n) == 0 && id);
    CHECK(n == strlen("/stock?item=coffee") && !memcmp(result, "/stock?item=coffee", n));
    CHECK(lb_network_error(page, id) == 0);
#ifdef LB_MANUAL_TICK
    CHECK(lb_next_wake(page, NULL) == 1);
    EVAL("let frames=0; requestAnimationFrame(()=>++frames); String(frames)", "0");
    CHECK(lb_next_wake(page, &delay) == 0 && delay > 0 && delay <= 17);
    for (unsigned i = 0; i < 24 && delay && delay <= 50; ++i) {
        struct timespec pause = { .tv_nsec = delay * 1000000L };
        CHECK(nanosleep(&pause, NULL) == 0);
        CHECK(lb_take_request(page, &destination, &id, result, sizeof(result), &n) == 0 && !id && !n);
        CHECK(lb_next_wake(page, &delay) == 0);
    }
    EVAL("String(frames)", "1");
    CHECK(!delay || delay > 50);
    EVAL("const later=setTimeout(()=>++frames,400); 'later'", "later");
    CHECK(lb_next_wake(page, &delay) == 0 && delay > 50 && delay <= 400);
    EVAL("const alarm=setTimeout(()=>++frames,30); 'armed'", "armed");
    CHECK(lb_next_wake(page, &delay) == 0 && delay && delay <= 30);
    EVAL("clearTimeout(alarm); 'cleared'", "cleared");
    CHECK(lb_take_request(page, &destination, &id, result, sizeof(result), &n) == 0 && !id);
    CHECK(lb_next_wake(page, &delay) == 0 && delay > 50 && delay <= 400);
    EVAL("clearTimeout(later); String(frames)", "1");
    CHECK(lb_next_wake(page, &delay) == 0 && (!delay || delay > 400));
#endif
    lb_close(page);
    CHECK(lb_identity(agent, platform, languages, 2) == 1);
#ifdef LB_MANUAL_TICK
    CHECK(lb_emulate(640, 480, us, utc) == 1);
    CHECK(lb_next_wake(page, &delay) == 1);
#endif
    puts("PASS");
    return 0;
}
