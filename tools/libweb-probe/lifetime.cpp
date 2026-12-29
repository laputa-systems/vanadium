#include "requests.h"
#include "loopback_hsts.h"
#include <LibCore/EventLoop.h>
#include <LibGC/Function.h>
#include <LibGfx/Forward.h>
#include <LibWeb/DOM/Document.h>
#include <LibWeb/HTML/EventLoop/EventLoop.h>
#include <LibWeb/HTML/EventLoop/TaskQueue.h>
#include <LibWeb/HTML/Scripting/TemporaryExecutionContext.h>
#include <AK/JsonObject.h>
#include <LibGC/BlockDescriptor.h>
#include <LibGC/Heap.h>
#include <stdio.h>
#include <string.h>

#define CHECK(test) do { if (!(test)) { fprintf(stderr, "failed line %d: %s\n", __LINE__, #test); return 1; } } while (0)
#define INPUT(s) reinterpret_cast<uint8_t const*>(s), sizeof(s) - 1
#define EVAL(source, expected) do { \
    CHECK(lb_eval(page, INPUT(source), result, sizeof(result), &n) == 0); \
    if (n != sizeof(expected) - 1 || memcmp(result, expected, n)) { \
        fprintf(stderr, "line %d expected %s, got %.*s\n", __LINE__, expected, static_cast<int>(n), result); \
        return 1; \
    } \
} while (0)

struct TextIdentity {
    char const* value;
    int64_t text {};
    int64_t parent {};
    bool found {};
};

static bool locate_text(void* context, lb_node const* node)
{
    auto& match = *static_cast<TextIdentity*>(context);
    if (node->type != 3 || node->value.length != strlen(match.value)
        || memcmp(node->value.data, match.value, node->value.length))
        return true;
    if (match.found || node->id == node->parent)
        return false;
    match.text = node->id;
    match.parent = node->parent;
    match.found = true;
    return true;
}

static unsigned microtasks;

static void queue_more_work()
{
    Web::HTML::queue_a_microtask(nullptr, GC::create_function(GC::Heap::the(), [] {
        if (++microtasks < 97)
            Core::deferred_invoke(queue_more_work);
    }));
}

static int check_turns(lb_page* page)
{
    auto& loop = Web::HTML::main_thread_event_loop();
    auto& settings = open_document(page)->relevant_settings_object();
    uint8_t path[8];
    size_t n;
    uint64_t id;
    uint32_t destination;
    uint32_t delay;
    static bool resumed;
    {
        Web::HTML::TemporaryExecutionContext context { settings, Web::HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
        auto pause = loop.pause(Web::HTML::EventLoop::UpdateTheRendering::No);
        Web::HTML::queue_global_task(Web::HTML::Task::Source::DOMManipulation, settings, GC::create_function(GC::Heap::the(), [] { resumed = true; }));
        CHECK(lb_take_request(page, &destination, &id, path, sizeof(path), &n) == 0 && !id && !n);
        CHECK(!resumed && !loop.task_queue().is_empty() && !loop.task_queue().has_runnable_tasks());
        CHECK(lb_next_wake(page, &delay) == 0 && delay != 1);
    }
    CHECK(lb_next_wake(page, &delay) == 0 && delay == 1);
    Core::deferred_invoke(queue_more_work);
    unsigned turns = 0;
    do {
        CHECK(++turns <= 8);
        CHECK(lb_take_request(page, &destination, &id, path, sizeof(path), &n) == 0 && !id && !n);
        CHECK(lb_next_wake(page, &delay) == 0);
    } while (microtasks < 97 && delay == 1);
    CHECK(resumed && turns > 1 && microtasks == 97);
    printf("deferred turns %u, microtasks %u\n", turns, microtasks);
    return 0;
}

static bool inspect(void* state, uint16_t const* name, size_t length, lb_field const* field)
{
    auto& index = *static_cast<unsigned*>(state);
    switch (index++) {
    case 0: return !name && field->kind == LB_OBJECT;
    case 1: return name && length == 1 && *name == 'x' && field->kind == LB_NUMBER && field->number == 42;
    case 2: return name && length == 1 && *name == 'y' && field->kind == LB_STRING && field->length == 1 && *field->text == 'a';
    default: return false;
    }
}

static int check_handles(lb_page* page)
{
    auto receive = [](void* state, uint16_t const* key, size_t length, lb_field const* field) {
        auto& kind = *static_cast<uint32_t*>(state);
        if (key || length || field->kind != kind || (kind == LB_NUMBER && field->number != 42))
            return false;
        kind = LB_UNDEFINED;
        return true;
    };
    uint32_t kind = LB_REF_OBJECT;
    lb_invocation retain { LB_RETAIN, 0, nullptr, 0 };
    CHECK(lb_inspect_object(page, 100, INPUT("({x:39, get error(){throw 1}, node:document.body})"), &retain, &kind, receive) == 0);
    CHECK(kind == LB_UNDEFINED);
    kind = LB_REF_NODE;
    CHECK(lb_inspect_object(page, 101, INPUT("document.body"), &retain, &kind, receive) == 0);
    CHECK(kind == LB_UNDEFINED);
    GC::Heap::the().collect_garbage_and_return_memory_to_system();
    uint16_t json[] { '{', '"', 'n', '"', ':', '3', '}' };
    lb_argument arguments[] { { 101, nullptr, 0 }, { 0, json, 7 }, { 0, nullptr, 0 } };
    lb_invocation call { LB_INVOKE_VALUE, 100, arguments, 3 };
    kind = LB_NUMBER;
    CHECK(lb_inspect_object(page, 102, INPUT("function(node,v,missing){return this.node===node && missing===undefined ? this.x+v.n : 0}"), &call, &kind, receive) == 0);
    CHECK(kind == LB_UNDEFINED);
    CHECK(lb_release_object(page, 101) && !lb_release_object(page, 101));
    CHECK(lb_inspect_object(page, 103, INPUT("function(){throw 1}"), &call, &kind, receive) == 1);
    CHECK(lb_release_object(page, 100));
    CHECK(lb_inspect_object(page, 104, INPUT("({})"), &retain, &kind, receive) == 2);
    CHECK(!lb_release_object(page, 104));
    kind = LB_REF_ARRAY;
    CHECK(lb_inspect_object(page, 105, INPUT("[]"), &retain, &kind, receive) == 0);
    puts("PASS rooted inspector receiver, node arguments and release");
    return 0;
}

class FixtureHSTS final : public Web::Fetch::Engine::KnownHSTSHostProvider {
public:
    Optional<bool> answer;

    Optional<bool> known_answer(String const&) const override { return answer; }
    void look_up(Web::Fetch::Infrastructure::FetchParams const&, String const&, Function<void(bool)>) override
    {
        VERIFY_NOT_REACHED();
    }
};

static int check_hsts()
{
    auto source = make_ref_counted<FixtureHSTS>();
    auto provider = make_ref_counted<LoopbackHSTS>(*source);
    auto local = "localhost"_string;
    auto other = "other.localhost"_string;
    CHECK(!provider->known_answer(local).has_value());
    CHECK(lb_address(INPUT("http://localhost:8000/menu")) == 0);
    CHECK(provider->known_answer(local) == false);
    CHECK(!provider->known_answer(other).has_value());
    source->answer = true;
    CHECK(provider->known_answer(local) == true);
    CHECK(provider->known_answer(other) == true);
    source->answer = false;
    CHECK(provider->known_answer(other) == false);
    source->answer.clear();
    lb_close(nullptr);
    CHECK(!provider->known_answer(local).has_value());
    puts("PASS loopback HSTS");
    return 0;
}

extern "C" Gfx::DecodedImageFrame* lb_canvas_blank(int, int);

static int check_canvas_bounds()
{
    static size_t requested;
    CHECK(!lb_canvas_blank(1, 1));
    auto refuse = [](uint8_t const*, uint32_t, uint32_t, uint8_t, void*, lb_resource_sink) { return false; };
    CHECK(lb_install_canvas_codecs([](size_t bytes) { requested = bytes; return -1; }, refuse, refuse));
    CHECK(!lb_canvas_blank(0, 1));
    CHECK(!lb_canvas_blank(1, -1));
    CHECK(!lb_canvas_blank(8193, 1));
    CHECK(!lb_canvas_blank(1, 8193));
    CHECK(!lb_canvas_blank(8192, 257));
    CHECK(!lb_canvas_blank(INT32_MAX, INT32_MAX));
    CHECK(!requested);
    CHECK(!lb_canvas_blank(8192, 256));
    CHECK(requested == (8u << 20));
    CHECK(!lb_canvas_blank(1, 1));
    CHECK(requested == 4);
    puts("PASS canvas limits and allocation refusal");
    return 0;
}

static int check_frame_owner()
{
    CHECK(lb_initialize() == 0);
    CHECK(lb_address(INPUT("http://127.0.0.1:8000/private")) == 0);
    static unsigned opens;
    static unsigned posts;
    lb_install_frame_sink([](lb_frame_action kind, lb_span data, uint32_t width, uint32_t height) {
        if (kind == LB_FRAME_POST && data.length && !width && !height) {
            ++posts;
            return true;
        }
        constexpr char expected[] = "http://localhost:8501/child";
        if (kind != LB_FRAME_OPEN || width != 160 || height != 80 || data.length != sizeof(expected) - 1 || memcmp(data.data, expected, data.length))
            return false;
        ++opens;
        return true;
    });
    auto* page = lb_open(INPUT("<!doctype html><title>Checkout</title><body>"
        "<iframe style='position:absolute;left:25px;top:19px;border:0' width=160 height=80 src='http://localhost:8501/child'></iframe>"));
    CHECK(page);
    pump_requests();
    CHECK(opens == 1 && lb_has_remote_frame());
    GC::Heap::the().collect_garbage_and_return_memory_to_system();
    CHECK(lb_frame_loaded());
    static uint8_t pixels[LB_WIDTH * LB_HEIGHT * 4];
    lb_layer layer { 160, 80, 0, 0, 0 };
    CHECK(lb_render_layer(page, LB_WIDTH, LB_HEIGHT, false, &layer, pixels, sizeof(pixels) - 1) != 0);
    CHECK(lb_present(page, LB_WIDTH, LB_HEIGHT, &layer, pixels, sizeof(pixels) - 1) != 0);
    CHECK(lb_present(page, LB_WIDTH, LB_HEIGHT, &layer, pixels, sizeof(pixels)) == 0);
    CHECK(lb_render_layer(page, LB_WIDTH, LB_HEIGHT, false, &layer, pixels, sizeof(pixels)) == 0);
    CHECK(layer.visible && layer.left == 25 && layer.top == 19);
    CHECK(pixels[(19 * LB_WIDTH + 24) * 4 + 3] == 255);
    CHECK(pixels[(19 * LB_WIDTH + 25) * 4 + 3] == 0);
    CHECK(pixels[(98 * LB_WIDTH + 184) * 4 + 3] == 0);
    CHECK(pixels[(98 * LB_WIDTH + 185) * 4 + 3] == 255);
    layer.width = 159;
    CHECK(lb_render_layer(page, LB_WIDTH, LB_HEIGHT, false, &layer, pixels, sizeof(pixels)) != 0);
    uint8_t result[512];
    size_t n = 0;
    EVAL("[frames.length,document.querySelector('iframe').contentDocument===null].join('|')", "1|true");
    EVAL("(()=>{try{return frames[0].document.title}catch(e){return e.name}})()", "SecurityError");
    EVAL("frames[0].postMessage('wrong',location.origin); 'ignored'", "ignored");
    pump_requests();
    CHECK(!posts);
    EVAL("frames[0].postMessage({kind:'tea'},'http://localhost:8501'); 'sent'", "sent");
    pump_requests();
    CHECK(posts == 1);
    CHECK(!lb_frame_beforeunload());
    EVAL("window.calls = 0; onbeforeunload = () => { calls++; }; location.assign('/other'); 'leaving'", "leaving");
    pump_requests();
    EVAL("String(calls)", "1");
    uint32_t mode = 0;
    CHECK(!lb_take_navigation(page, &mode, result, sizeof(result), &n));
    CHECK(mode == LB_NAVIGATION_PUSH && n == 6 && !memcmp(result, "/other", 6));
    EVAL("document.querySelector('iframe').remove(); 'removed'", "removed");
    pump_requests();
    CHECK(!lb_has_remote_frame() && !lb_frame_loaded());
    lb_close(page);
    puts("PASS remote frame ownership and target origin");
    return 0;
}

static int check_cross_site_frame()
{
    CHECK(lb_initialize_frame() == 0);
    static unsigned reloads;
    lb_install_frame_sink([](lb_frame_action kind, lb_span data, uint32_t width, uint32_t height) {
        if (kind != LB_FRAME_RELOAD || data.length || width || height)
            return false;
        ++reloads;
        return true;
    });
    CHECK(lb_frame_address({ INPUT("http://localhost:8501/child") }, { INPUT("http://127.0.0.1:8000/") }) == 0);
    auto* page = lb_open(INPUT("<!doctype html><title>Order</title><script>window.parents = [top === parent, parent !== window].join('|')</script>"));
    CHECK(page);
    uint8_t result[512];
    size_t n = 0;
    EVAL("parents", "true|true");
    EVAL("document.referrer", "http://127.0.0.1:8000/");
    EVAL("location.href", "http://localhost:8501/child");
    EVAL("(() => { try { return parent.document.title; } catch (e) { return e.name; } })()", "SecurityError");
    GC::Heap::the().collect_garbage_and_return_memory_to_system();
    EVAL("document.title", "Order");
    EVAL("parent === top && self !== parent ? 'remote' : 'local'", "remote");
    EVAL("location.reload(); 'scheduled'", "scheduled");
    pump_requests();
    CHECK(reloads == 1);
    EVAL("window.calls = 0; onbeforeunload = () => { calls++; }; 'listening'", "listening");
    CHECK(lb_frame_beforeunload());
    EVAL("String(calls)", "1");
    lb_close(page);
    puts("PASS remote frame parent isolation and reload");
    return 0;
}

int main(int argc, char** argv)
{
    if (argc == 2 && !strcmp(argv[1], "--frame-owner"))
        return check_frame_owner();
    if (argc == 2 && !strcmp(argv[1], "--frame-root"))
        return check_cross_site_frame();
    if (argc != 1 && (argc != 2 || (strcmp(argv[1], "--nonpage") && strcmp(argv[1], "--stop-before-open") && strcmp(argv[1], "--hsts")))) {
        fputs("usage: lifetime [--nonpage|--stop-before-open|--hsts|--frame-root|--frame-owner]\n", stderr);
        return 2;
    }
    if (argc == 2 && !strcmp(argv[1], "--nonpage")) {
        CHECK(!gc_card_table && !GC::g_block_descriptors);
        CHECK(lb_initialize() == 1);
        return 0;
    }
    CHECK(gc_card_table && GC::g_block_descriptors);
    CHECK(lb_initialize() == 0);
    CHECK(lb_initialize() == 1);
    CHECK(lb_take_service_state() == LB_SERVICE_FAILED);
    CHECK(lb_update_service(LB_SERVICE_ACTIVE) == 1);
    if (argc == 2 && !strcmp(argv[1], "--hsts"))
        return check_hsts();
    if (argc == 2) {
        lb_close(nullptr);
        CHECK(!lb_open(INPUT("<p>late</p>")));
        return 0;
    }
    auto& heap = GC::Heap::the();
    heap.collect_garbage_and_return_memory_to_system();
    heap.enable_stats();
    CHECK(check_canvas_bounds() == 0);
    CHECK(lb_install_resources([](uint32_t, const uint8_t*, size_t, void*, lb_resource_sink) -> uint32_t { return 0; }));
    CHECK(lb_address(INPUT("http://127.0.0.1:8000/menu")) == 0);
    auto* page = lb_open(INPUT("<!doctype html><title>Live</title><div id=a>pending</div>"));
    CHECK(page);
    uint8_t result[512];
    size_t n;
    CHECK(check_turns(page) == 0);
    CHECK(check_handles(page) == 0);
    EVAL("const key={}, outer=new WeakMap(), inner=new WeakMap();"
        "const item=document.getElementById('a'); const root={};"
        "const received=e=>{item.textContent=e.target.responseText; queueMicrotask(()=>item.dataset.done='yes')};"
        "function send(){const request=new XMLHttpRequest(); request.onload=received;"
        "request.open('GET','/next'); request.send(); return request}"
        "send(); item.textContent", "pending");
    TextIdentity pending { "pending" };
    CHECK(lb_snapshot(page, &pending, locate_text) == 0 && pending.found);
    uint64_t id;
    uint32_t destination;
    CHECK(lb_take_request(page, &destination, &id, result, sizeof(result), &n) == 0 && id && n == 5 && !memcmp(result, "/next", n));
    heap.collect_garbage_and_return_memory_to_system();
    EVAL("let seen, tokenSeen; const delivered=[];"
        "const registry=new FinalizationRegistry(name=>delivered.push(name));"
        "const tokens=Array.from({length:64},(_,i)=>i%2?{}:Symbol());"
        "for (const live of tokens) registry.register(key,'live',live);"
        "registry.unregister({});"
        "function register(){"
        "const t={}; tokenSeen=new WeakRef(t); registry.register(key,'live',t); registry.register(t,'token',t);"
        "seen=new WeakRef({v:44}); registry.register(seen.deref(),'plain');"
        "root.extra={v:1}; return String(seen.deref().v + root.extra.v)} 'ready'", "ready");
    EVAL("const indexed=new FinalizationRegistry(()=>delivered.push('unexpected'));"
        "let expired, doomed;"
        "for (const token of tokens) indexed.register(key,'held',token);"
        "(()=>{const token={}; expired=new WeakRef(token);"
        "indexed.register(key,1,token); indexed.register(key,2,token)})();"
        "String(indexed.unregister({}))", "false");
    heap.collect_garbage_and_return_memory_to_system();
    EVAL("for (const token of tokens) indexed.register(key,'again',token);"
        "String(!expired.deref()&&indexed.unregister(tokens[0])&&!indexed.unregister(tokens[0]))", "true");
    EVAL("(()=>{const target={}; doomed=new WeakRef(target); indexed.register(target,'cancel',tokens[0])})();"
        "'queued'", "queued");
    heap.collect_garbage_and_return_memory_to_system();
    EVAL("String(!doomed.deref()&&indexed.unregister(tokens[0])&&!indexed.unregister(tokens[0]))", "true");
    AK::JsonObject start;
    heap.add_stats(start);
    auto before = start.get_u64("gc.collections"sv);
    heap.set_should_collect_on_every_allocation(true);
    EVAL("register()", "45");
    heap.set_should_collect_on_every_allocation(false);
    AK::JsonObject finish;
    heap.add_stats(finish);
    auto after = finish.get_u64("gc.collections"sv);
    CHECK(before.has_value() && after.has_value() && after.value() > before.value());
    EVAL("(()=>{const weakKey={}; outer.set(key,weakKey);"
        "inner.set(weakKey,{x:42,y:item.id}); root.child={value:43};"
        "for (let i=0;i<50000;i++) root.slot={index:i};"
        "return String(root.child.value)})()", "43");
    for (unsigned round = 0; round < 4; ++round) {
        EVAL("root.bucket=Array.from({length:8192},(_,i)=>({i}));String(root.bucket[8191].i)", "8191");
        heap.collect_garbage(GC::Heap::CollectionType::CollectYoungGarbage);
        EVAL("[document.title,item.textContent,root.child.value,root.bucket[8191].i].join('|')", "Live|pending|43|8191");
        EVAL("root.bucket=null; String(root.slot.index)", "49999");
        heap.collect_garbage_and_return_memory_to_system();
        unsigned fields = 0;
        CHECK(lb_inspect(page, INPUT("inner.get(outer.get(key))"), &fields, inspect) == 0 && fields == 3);
    }
    int active = 0;
    CHECK(lb_check_request(page, id, &active) == 0 && active);
    TextIdentity still_pending { "pending" };
    CHECK(lb_snapshot(page, &still_pending, locate_text) == 0 && still_pending.found);
    CHECK(still_pending.text == pending.text && still_pending.parent == pending.parent);
    CHECK(lb_response(page, id, 200, LB_RESPONSE_TEXT, INPUT("done")) == 0);
    heap.collect_garbage_and_return_memory_to_system();
    EVAL("item.textContent+'|'+item.dataset.done", "done|yes");
    TextIdentity replacement { "done" };
    CHECK(lb_snapshot(page, &replacement, locate_text) == 0 && replacement.found);
    CHECK(replacement.text != pending.text && replacement.parent == pending.parent);
    EVAL("let aborted=0; const stopped=()=>++aborted;"
        "function cancelable(){const xhr=send(); xhr.onabort=stopped; return xhr}"
        "cancelable().abort(); String(aborted)", "1");
    heap.collect_garbage_and_return_memory_to_system();
    uint64_t next;
    CHECK(lb_take_request(page, &destination, &next, result, sizeof(result), &n) == 0 && !next && !n);
    EVAL("let cancel=cancelable(); String(cancel.readyState)", "1");
    CHECK(lb_take_request(page, &destination, &next, result, sizeof(result), &n) == 0 && next > id);
    heap.collect_garbage(GC::Heap::CollectionType::CollectYoungGarbage);
    EVAL("cancel.abort(); cancel=null; String(aborted)", "2");
    heap.collect_garbage_and_return_memory_to_system();
    CHECK(lb_take_request(page, &destination, &id, result, sizeof(result), &n) == 0 && !id);
    static bool dispatched;
    Core::deferred_invoke([] { dispatched = true; });
    CHECK(lb_check_request(page, next, &active) == 0 && !active);
    CHECK(!dispatched && pending_request_count() == 1);
    CHECK(lb_response(page, next, 200, LB_RESPONSE_TEXT, INPUT("aborted")) == 0);
    CHECK(!dispatched && pending_request_count() == 0);
    CHECK(lb_response(page, next, 200, LB_RESPONSE_TEXT, INPUT("stale")) == 1);
    CHECK(lb_take_request(page, &destination, &id, result, sizeof(result), &n) == 0 && !id && dispatched);
    EVAL("send(); send(); send(); send(); item.textContent+'|'+aborted", "done|2");
    CHECK(lb_take_request(page, &destination, &id, result, sizeof(result), &n) == 0 && id > next);
    uint64_t second, third;
    CHECK(lb_take_request(page, &destination, &second, result, sizeof(result), &n) == 0 && second > id);
    CHECK(lb_take_request(page, &destination, &third, result, sizeof(result), &n) == 0 && third > second);
    heap.collect_garbage(GC::Heap::CollectionType::CollectYoungGarbage);
    heap.collect_garbage_and_return_memory_to_system();
    CHECK(lb_response(page, third, 200, LB_RESPONSE_TEXT, INPUT("third")) == 0);
    EVAL("item.textContent", "third");
    heap.collect_garbage_and_return_memory_to_system();
    CHECK(lb_response(page, second, 200, LB_RESPONSE_TEXT, INPUT("second")) == 0);
    EVAL("item.textContent", "second");
    CHECK(lb_check_request(page, id, &active) == 0 && active);
    AK::JsonObject stats;
    heap.add_stats(stats);
    auto collections = stats.get_u64("gc.collections"sv);
    auto minor = stats.get_u64("gc.minor_collections"sv);
    CHECK(collections.has_value() && minor.has_value() && minor.value() >= 4 && collections.value() >= minor.value() + 8);
    printf("collections %llu, minor %llu\n", static_cast<unsigned long long>(collections.value()), static_cast<unsigned long long>(minor.value()));
    EVAL("[!!seen.deref(),!!tokenSeen.deref(),delivered.sort().join(',')].join('|')", "false|false|plain,token");
    EVAL("for (const live of tokens) registry.register(key,'second',live);"
        "String(tokens.reverse().every(t=>registry.unregister(t)&&!registry.unregister(t)))", "true");
    auto reject = [](void* state, uint16_t const* name, size_t, lb_field const* field) {
        auto& count = *static_cast<unsigned*>(state);
        return !count++ && !name && field->kind == LB_NUMBER && field->number == 42;
    };
    unsigned rejections = 0;
    CHECK(lb_await(page, 21, INPUT("Promise.reject(42)"), &rejections, reject) == 5 && rejections == 1);
    rejections = 0;
    int status = lb_await(page, 22, INPUT("Promise.resolve().then(() => { throw 42 })"), &rejections, reject);
    if (status == 3)
        status = lb_poll_awaited(page, 22, &rejections, reject);
    CHECK(status == 5 && rejections == 1);
    CHECK(lb_await(page, 23, INPUT("Promise.reject({})"), &rejections, reject) == 4 && rejections == 1);
    EVAL("'still live'", "still live");
    unsigned fields = 0;
    CHECK(lb_await(page, 0, INPUT("1"), &fields, inspect) == 1);
    CHECK(lb_inspect(page, INPUT("Promise.resolve(1)"), &fields, inspect) == 2 && fields == 0);
    CHECK(lb_await(page, 1, INPUT("Promise.resolve({x:42,y:'a'})"), &fields, inspect) == 0 && fields == 3);
    fields = 0;
    CHECK(lb_await(page, 2, INPUT("new Promise(done => window.finishProbe = done)"), &fields, inspect) == 3);
    CHECK(lb_await(page, 2, INPUT("finishProbe(null)"), &fields, inspect) == 6);
    CHECK(lb_poll_awaited(page, 2, &fields, inspect) == 3 && fields == 0);
    heap.collect_garbage(GC::Heap::CollectionType::CollectYoungGarbage);
    EVAL("finishProbe({x:42,y:'a'});delete window.finishProbe;'settled'", "settled");
    CHECK(lb_collect_garbage(nullptr) == 1);
    AK::JsonObject before_collection;
    heap.add_stats(before_collection);
    auto before_count = before_collection.get_u64("gc.collections"sv);
    CHECK(lb_collect_garbage(page) == 0);
    AK::JsonObject after_collection;
    heap.add_stats(after_collection);
    auto after_count = after_collection.get_u64("gc.collections"sv);
    CHECK(before_count.has_value() && after_count.has_value() && after_count.value() > before_count.value());
    CHECK(lb_poll_awaited(page, 2, &fields, inspect) == 0 && fields == 3);
    CHECK(lb_poll_awaited(page, 2, &fields, inspect) == 1);
    CHECK(!lb_cancel_awaited(page, 2));
    fields = 0;
    for (uint64_t slot = 3; slot < 19; ++slot)
        CHECK(lb_await(page, slot, INPUT("new Promise(() => {})"), &fields, inspect) == 3);
    CHECK(lb_await(page, 19, INPUT("window.unexpected = 1"), &fields, inspect) == 6);
    EVAL("typeof window.unexpected", "undefined");
    CHECK(!lb_cancel_awaited(page, 0) && !lb_cancel_awaited(page, 19));
    CHECK(lb_cancel_awaited(page, 10) && !lb_cancel_awaited(page, 10));
    CHECK(lb_poll_awaited(page, 10, &fields, inspect) == 1);
    CHECK(lb_await(page, 20, INPUT("new Promise(() => {})"), &fields, inspect) == 3 && fields == 0);
    CHECK(pending_request_count() == 2);
    lb_close(page);
    CHECK(lb_collect_garbage(page) == 1);
    CHECK(lb_poll_awaited(page, 20, &fields, inspect) == 1 && !lb_cancel_awaited(page, 20));
    CHECK(pending_request_count() == 0);
    heap.collect_garbage_and_return_memory_to_system();
    CHECK(lb_check_request(page, id, &active) == 1);
    CHECK(lb_response(page, id, 200, LB_RESPONSE_TEXT, INPUT("late")) == 1);
    CHECK(lb_title(page, result, sizeof(result), &n) == 1);
    CHECK(lb_initialize() == 1);
    return 0;
}
