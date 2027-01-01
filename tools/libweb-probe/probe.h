#ifndef LIBWEB_PROBE_H
#define LIBWEB_PROBE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

struct lb_page;
struct lb_span;

// Trusted, self-contained UTF-8 fixtures only. One page per fresh process.
// Call once on the initial thread before handing any input to the probe.
int lb_initialize(void);
struct lb_page* lb_open(const uint8_t* html, size_t length);

// Runs once. On success copies exactly *written UTF-8 bytes without a terminator.
// 1 invalid input, 2 no string completion, 3 insufficient capacity (*written
// gives the required size). A short output buffer does not undo script effects.
int lb_eval(struct lb_page* page, const uint8_t* source, size_t length,
    uint8_t* output, size_t capacity, size_t* written);

// --local-page only. Run once and synchronously borrow the result as
// a primitive, plain data object or dense array. The first callback has
// a null key. Object fields follow in enumeration order. Each nested
// collection ends with LB_END and a non-null empty key. Only the root
// ends implicitly. Limit the walk to 64 levels and 16384 values.
// Array members follow in index order with a non-null, zero-length key.
// Empty names are distinct from the null key. All strings are UTF-16 code
// units. Do not reenter or retain pointers. Return false to stop reading.
// 0 success, 1 invalid argument, 2 unsupported result or stopped, 4 threw.
// Discard partial output on any error. Evaluation effects persist.
enum lb_kind {
    LB_UNDEFINED, LB_NULL, LB_FALSE, LB_TRUE, LB_NUMBER, LB_STRING, LB_OBJECT,
    LB_REF_OBJECT, LB_REF_FUNCTION, LB_REF_ARRAY, LB_REF_NODE, LB_REF_PROMISE,
    LB_ARRAY, LB_END,
};
struct lb_field {
    uint32_t kind;
    double number;
    const uint16_t* text;
    size_t length;
};
typedef bool (*lb_emit)(void*, const uint16_t*, size_t, const struct lb_field*);
int lb_inspect(struct lb_page*, const uint8_t* source, size_t length, void* context, lb_emit);

// Inspector worlds occupy unused document slots 1..32 until close.
// Preloaded extension worlds cannot be created or selected for inspection.
// lb_inspect_world shares the synchronous borrowing contract of lb_inspect.
bool lb_create_world(struct lb_page*, uint8_t slot);
int lb_inspect_world(struct lb_page*, uint8_t slot, const uint8_t* source, size_t length, void* context, lb_emit);

// Only an empty slot can receive an installer. Only an extension slot
// accepts a script here. Use a fresh nonzero request ID. A returned Promise
// follows lb_await's poll, cancellation and page lifetime rules.
bool lb_install_extension(struct lb_page*, uint8_t slot, struct lb_span source);
int lb_inspect_extension(struct lb_page*, uint8_t slot, uint64_t id, const uint8_t* source, size_t length, void* context, lb_emit);

// As for lb_inspect, with a nonzero, never-reused document request ID.
// RETAIN runs the source as an expression. INVOKE takes an unwrapped
// function declaration. A handle result emits one LB_REF_* kind with no
// fields and uses the request ID as its key. Release each successful root
// when its session ends. Closing the page also releases outstanding roots.
enum lb_operation { LB_RETAIN, LB_INVOKE_RETAIN, LB_INVOKE_VALUE, LB_INVOKE_AWAIT };
struct lb_argument {
    uint64_t object; // Zero for JSON or undefined.
    const uint16_t* json;
    size_t length; // Zero for an object or undefined.
};
struct lb_invocation {
    uint32_t operation;
    uint64_t receiver; // Zero for the main global.
    const struct lb_argument* arguments;
    size_t count;
};
// Borrow at most 64 arguments and their aligned JSON code units until
// return. Use the lb_await polling contract for LB_INVOKE_AWAIT.
int lb_inspect_object(struct lb_page*, uint64_t id, const uint8_t*, size_t, const struct lb_invocation*, void*, lb_emit);
bool lb_release_object(struct lb_page*, uint64_t id);

// Same source and callback contract as lb_inspect. The nonzero ID belongs
// to one command in this page. Await only genuine JS promises. Status 3
// retains a collector root until poll returns a final result, cancellation
// or page close. Poll never runs the source again or advances the event loop.
// Status 5 emits a primitive rejection reason. Status 6 refuses a duplicate
// pending ID or a seventeenth outstanding evaluation before executing it.
int lb_await(struct lb_page*, uint64_t id, const uint8_t* source, size_t length, void* context, lb_emit);
int lb_poll_awaited(struct lb_page*, uint64_t id, void* context, lb_emit);
bool lb_cancel_awaited(struct lb_page*, uint64_t id);

// --local-page binding in the matching LibWeb variant. Install once before
// lb_open. Borrow all UTF-16 spans only for this call. Use the sink exactly
// once to return a cookie, key or value. Never reenter the VM. Return 0 on
// success (the key count for length), -1 missing, -2 denied, -3 quota,
// -4 limit or -5 internal. Installation rejects null and duplicate callbacks.
enum lb_service {
    LB_READ_COOKIE, LB_WRITE_COOKIE, LB_LENGTH, LB_KEY, LB_GET, LB_SET, LB_REMOVE, LB_CLEAR,
    // Extension reads supply only a key. Writes supply one JSON object in value.
    LB_EXTENSION_GET, LB_EXTENSION_SET,
    // No arguments. Query emits one JSON array. Open returns no data.
    LB_QUERY_ACTIVE_TAB, LB_OPEN_EXTENSION_OPTIONS,
    // Acquire with index = request number, key = name and value = client label.
    LB_LOCK_EXCLUSIVE, LB_LOCK_SHARED, LB_TRY_EXCLUSIVE, LB_TRY_SHARED, LB_LOCK_STEAL,
    // Abort/release take an index. Retire takes a label. Query emits the snapshot.
    LB_LOCK_ABORT, LB_LOCK_RELEASE, LB_LOCK_RETIRE, LB_LOCK_QUERY,
};
struct lb_service_request {
    uint32_t operation;
    uint32_t index;
    const uint16_t* key;
    size_t key_length;
    const uint16_t* value;
    size_t value_length;
    // One selects the tab's session area for LB_LENGTH through LB_CLEAR. Zero otherwise.
    uint32_t session_storage;
};
typedef bool (*lb_text)(void*, const uint16_t*, size_t);
typedef int32_t (*lb_send)(const struct lb_service_request*, void*, lb_text);
bool lb_install_services(lb_send);

// Install before lb_address to enable the browser resource service.
// It handles same-origin requests through lb_take_request below. For
// parser resources, call the sink once synchronously and return its result,
// or return false on failure. Same-origin styles and scripts receive a
// serialized path and optional query (4096 bytes total) and require UTF-8.
// Images carry a complete PNG, JPEG or WebP in the static page. An absolute
// image URL is for observation only. Its sink rejects all bytes.
// For a child document the callback
// receives the serialized path and optional query and returns UTF-8 HTML.
// Borrow all spans for one call. Never retain pointers or reenter the VM.
enum lb_destination { LB_STYLE, LB_CLASSIC_SCRIPT, LB_IMAGE, LB_CHILD_DOCUMENT, LB_FONT, LB_CORS_STYLE, LB_CORS_SCRIPT };
typedef bool (*lb_resource_sink)(void*, const uint8_t*, size_t);
// A successful fetch returns its nonzero commit-local resource serial. Zero marks refusal.
typedef uint32_t (*lb_fetch)(uint32_t, const uint8_t*, size_t, void*, lb_resource_sink);
bool lb_install_resources(lb_fetch);

// Static page only. Register after lb_install_resources, before setting an address.
// Only this callback receives LB_CORS_STYLE and LB_CORS_SCRIPT, with the full
// HTTPS URL. Success attests to a 200 response with the matching MIME type,
// wildcard CORS and no credentials or redirects. Reject unverified responses.
bool lb_install_recorded_assets(lb_fetch);

// Static page only. Decode synchronously without reentering the page. Borrow
// the input for this call. Transfer a size-sealed, non-executable local file
// with width * height * 4 straight RGBA bytes, or return -1 on failure.
typedef int (*lb_decode_image)(const uint8_t*, size_t, uint32_t* width, uint32_t* height);
bool lb_install_image_decoder(lb_decode_image);

// Return a newly zeroed local pixel file of exactly the
// requested byte length with the same size and execution seals, or -1.
typedef int (*lb_blank_pixels)(size_t);
// The static sRGB canvas lends exactly width * height * 4 premultiplied
// BGRA bytes. Call the sink once before returning success. Never reenter.
typedef bool (*lb_encode_canvas)(const uint8_t*, uint32_t width, uint32_t height, uint8_t quality, void*, lb_resource_sink);
bool lb_install_canvas_codecs(lb_blank_pixels, lb_encode_canvas jpeg, lb_encode_canvas webp);

// Same output contract as lb_eval. Serializes the live HTML document.
// The static client returns 2 after a rejected navigation.
int lb_serialize(struct lb_page* page, uint8_t* output, size_t capacity, size_t* written);

// --local-page only. Resize the open page and return scale-one CSS metrics.
// The client excludes classic 15px gutters. The next lb_render writes the
// full requested viewport. Return 0 success, 1 invalid, 2 unsupported.
struct lb_metrics {
    uint32_t client_width;
    uint32_t client_height;
    uint32_t content_width;
    uint32_t content_height;
    uint32_t x;
    uint32_t y;
};
int lb_viewport(struct lb_page*, uint32_t width, uint32_t height, struct lb_metrics*);
// Address light DOM nodes by zero-based pre-order index, like the node
// records of lb_snapshot without attribute records. Return a single
// viewport-relative border rectangle for a block. Zero is the document.
struct lb_rect {
    double x;
    double y;
    double width;
    double height;
};
int lb_bounds(struct lb_page*, uint32_t node, struct lb_rect*);
// Emit committed element boxes in snapshot order. Borrow all rectangles
// synchronously. Never reenter the page. Return 3 on sink refusal.
typedef bool (*lb_box_sink)(void*, uint32_t, const struct lb_rect* content, const struct lb_rect* padding, const struct lb_rect* border, const struct lb_rect* margin);
int lb_boxes(struct lb_page*, void* context, lb_box_sink);
// Retain a light DOM node in the page realm. Use lb_release_object to drop
// it. Return 1 for invalid input, 2 for missing node, 6 for full or reused ID.
int lb_resolve_node(struct lb_page*, uint32_t node, uint64_t id);
// Emit getClientRects() fragments in order, including none for hidden
// elements. For a text node use a range covering its contents. Lend
// the context only for this call.
// Return false from the sink to stop. Never reenter the page. Return 0 for
// success, 1 for bad input, 2 for a missing or unsupported node, 3 on refusal.
typedef bool (*lb_rect_sink)(void*, double x, double y, double width, double height);
int lb_fragments(struct lb_page*, uint32_t node, void* context, lb_rect_sink);
// Select one file on a connected file input using its snapshot record ID.
// The static page copies both spans synchronously. Name is a validated UTF-8
// basename, never the path. Returns 2 for a stale or unsuitable control.
#ifdef LB_MANUAL_TICK
int lb_select_file(struct lb_page*, int64_t node_id, struct lb_span name, struct lb_span body);
#endif
// Return the first selector match in scope. Index zero means no match.
// Invalid selectors and scopes return 2. The selector is a UTF-16 span.
int lb_query(struct lb_page*, uint32_t scope, const uint16_t* selector, size_t length, uint32_t* index);
// Apply a clamped whole-pixel offset or dispatch a wheel event in the current client.
int lb_scroll(struct lb_page*, uint32_t x, uint32_t y);
// A mouse or wheel result of 3 writes a child-local device point.
// Only the browser can forward the original action to the current child.
struct lb_frame_point {
    uint32_t x;
    uint32_t y;
};
int lb_wheel(struct lb_page*, double x, double y, double delta_x, double delta_y, struct lb_frame_point* child);
// Like lb_render, for the current content size. Preserve viewport layout and offset.
int lb_capture(struct lb_page*, uint32_t width, uint32_t height, uint8_t*, size_t capacity, size_t* written);

// Scale-one coordinates in the current client (initially LB_WIDTH by LB_HEIGHT), floored
// to device pixels. Move takes count 0. Alternate primary presses (1..255)
// and releases (0..255). The press count determines release and click detail.
// 0 dispatched (including preventDefault), 1 invalid input, 2 dropped.
enum lb_mouse_action {
    LB_MOUSE_MOVE = 0,
    LB_MOUSE_PRESS = 1,
    LB_MOUSE_RELEASE = 2,
};
int lb_mouse(struct lb_page* page, double x, double y, unsigned action, unsigned click_count, struct lb_frame_point* child);

#define LB_WIDTH 800
#define LB_HEIGHT 600

// --pixels, --local-pixels and --local-page write a tightly packed, top-down,
// premultiplied RGBA8 viewport. 0 success, 1 invalid input, 2 raster
// failure, 3 insufficient capacity (*written gives the required size).
// The static client also returns 2 after a rejected navigation or missing
// network image. Both capture paths publish zero bytes on that error.
int lb_render(struct lb_page* page, uint8_t* output, size_t capacity, size_t* written);

// In --requests and --local-page, configure the freshly initialized
// document before lb_open. Spans are borrowed only for this call.
// The shared build requires the native platform. Accept one address,
// either about:blank with optional fragment, an opaque
// data:text/html, document or a canonical credential-free HTTP URL
// on exactly 127.0.0.1 or localhost. Return 0 for success and 1 for
// unsupported values or an invalid lifecycle.
struct lb_span {
    const uint8_t* data;
    size_t length;
};
// Drain one top-level blob offer. The sink may only copy the spans.
// Their storage belongs to the document and expires on return.
typedef void (*lb_download_sink)(void*, struct lb_span address, struct lb_span name, struct lb_span body);
bool lb_take_download(struct lb_page*, void*, lb_download_sink);
// Lend bytes only for the local, live extension document's own URL.
// The sink must copy synchronously without entering the VM.
bool lb_read_extension_blob(struct lb_page*, struct lb_span, void*, lb_resource_sink);
// Static service-worker role. Exactly one top-level client can register a
// same-origin classic script at its default scope for the document lifetime.
typedef bool (*lb_register_service)(void* relay, struct lb_span path, struct lb_span environment, bool module);
void lb_install_service(lb_register_service);
void* lb_service_channel(uint64_t id);
// Signed int on the Rust FFI boundary. The receiver validates each transition.
enum lb_registration
#ifdef __cplusplus
    : int
#endif
{
    LB_SERVICE_BAD_TYPE = -2,
    LB_SERVICE_FAILED = -1,
    LB_SERVICE_IDLE,
    LB_SERVICE_INSTALLING,
    LB_SERVICE_ACTIVE,
    LB_SERVICE_CLAIMED,
};
int lb_update_service(enum lb_registration state);

int lb_initialize_service(void);
void* lb_run_service(struct lb_span address, struct lb_span environment, struct lb_span source, bool module);
enum lb_registration lb_take_service_state(void);

// Only the browser supplies the installed module and its private API preload.
void* lb_run_extension(struct lb_span address, struct lb_span preload, struct lb_span source, bool allow_wasm);
enum lb_tab_event { LB_TAB_LOADING = 1, LB_TAB_COMPLETE = 2, LB_TAB_REMOVED = 3 };
bool lb_notify_tab(uint32_t tab, uint32_t window, enum lb_tab_event event);
// The browser supplies the selected tab and a declared 1..64 byte command
// name made of ASCII letters, digits, hyphens and underscores.
bool lb_notify_command(uint32_t tab, uint32_t window, struct lb_span name);
// Notify the active worker only. Borrow 1..4096 UTF-8 bytes until return.
bool lb_notify_headers(uint32_t tab, struct lb_span details);
// Alarms have no originating tab. Borrow 1..4096 UTF-8 bytes until return.
bool lb_notify_alarm(struct lb_span details);
// The browser supplies the sender's tab number (zero for a popup) on a message
// or connection. Later events on the same port name just the worker's serial.
enum lb_extension_kind { LB_MESSAGE, LB_CONNECT, LB_POST, LB_DISCONNECT, LB_UNANSWERED, LB_BROADCAST, LB_DOCUMENT_REPLY };
bool lb_extension_request(uint32_t serial, uint32_t tab, struct lb_span text, enum lb_extension_kind);
// For a website caller, deliver the browser's tab and committed URL separately
// from the caller's JSON. Borrow both UTF-8 spans (1..4096 bytes) until return.
bool lb_external_message(uint32_t serial, uint32_t tab, struct lb_span url, struct lb_span json);
// Consume at most one script close request from this installed document.
bool lb_take_popup_close(struct lb_page*);
bool lb_extension_result(uint32_t serial, struct lb_span json);
// A grant or displacement runs on the active page's VM thread.
bool lb_web_lock_notice(struct lb_page*, uint32_t number, bool stolen);
bool lb_extension_reply(struct lb_page*, uint8_t slot, uint32_t serial, struct lb_span text, enum lb_extension_kind);
// The caller initializes *serial to zero and supplies capacity writable bytes.
// At zero capacity buffer may be NULL. Empty messages still deliver metadata.
// If the result exceeds capacity, nothing was written or removed. Retry with
// that many bytes. Functions take up to 8192 bytes, other messages up to 4096.
// With tab zero, kind is an lb_extension_kind, a worker operation or
// an isolated document asking to copy nonempty plain text (21).
// Worker alarm requests supply a name (22) or decimal delay and period
// in milliseconds followed by the name, separated by two LF bytes (23).
// Basic notifications (20) supply title, message and packaged icon URL,
// separated by two LF bytes. An empty LB_MESSAGE closes a
// request without a reply value. A nonzero tab is a worker request with a function
// (1), an isolated file for the top frame (2) or all frames (3), or a
// main-world file for the top frame (4). Per-tab action calls use a get/set
// pair for title (5/6), badge text (7/8) and background (9/10). Getters
// pass empty text. A color setter supplies eight hex digits in RGBA order.
size_t lb_take_extension(uint8_t* slot, uint32_t* serial, uint32_t* tab, uint8_t* kind, uint8_t* buffer, size_t capacity);
void lb_clear_extension(void);
// Borrow the worker realm, client identity, URL and origin only for delivery.
typedef bool (*lb_service_receive)(void* settings, void* global, struct lb_span id, struct lb_span url, void const* origin, void* channel, struct lb_span data);
bool lb_service_message(void* channel, struct lb_span data, lb_service_receive receive);

// The caller selects the live extension document. The callback borrows its
// settings, the same-origin worker URL, the serialized origin and record.
typedef bool (*lb_client_receive)(void* settings, struct lb_span source, struct lb_span origin, void* channel, struct lb_span data);
bool lb_client_message(struct lb_page*, struct lb_span source, void* channel, struct lb_span data, lb_client_receive receive);

// Static dedicated-worker role, mutually exclusive with lb_initialize.
// Initialize once before confinement. Then borrow a verified HTTP address,
// a descriptor-free owner snapshot and UTF-8 entry script for one call.
// The returned opaque relay port stays rooted for the life of this process.
// A null port indicates failure. Never start a second agent in this process.
int lb_initialize_dedicated(void);
// Borrow the current worker's GC-rooted port on its owning thread.
void* lb_worker_relay(void);
void* lb_run_dedicated(struct lb_span address, struct lb_span name, struct lb_span environment, struct lb_span source, bool module);
// Same borrowed value sink as lb_inspect. Its only realm is this worker's.
int lb_inspect_dedicated(const uint8_t* source, size_t length, void* context, lb_emit);
// Pump one turn. Return 0 for success, 1 on close, -1 for a failed module graph.
// A zero delay means idle.
int lb_step_dedicated(uint32_t* delay);

// Slot zero runs in the page. Slots 1..32 select document-local wrapper
// worlds on the static page. No slot conveys a browser permission.
// Only the first preload on an HTTP(S) document may use LB_EXTERNAL_WORLD.
// It installs the website messaging API in the main world before page scripts.
enum { LB_EXTERNAL_WORLD = 255 };
struct lb_preload {
    struct lb_span source;
    uint8_t world;
};
// As lb_open, but run the ordered UTF-8 scripts on the empty document
// before parsing. Validate up to 128 scripts and a combined 524288
// UTF-16 code units before changing the document. Borrow the spans
// only until return. A throw does not prevent later scripts or parsing.
struct lb_page* lb_open_with_scripts(const uint8_t* html, size_t length, const struct lb_preload* scripts, size_t count);
// The static page accepts these document encodings after the browser's
// prescan. The byte limit applies before decoding. Scripts remain UTF-8.
// Invalid encodings and invalid UTF-8 fail before running any scripts.
enum lb_document_encoding { LB_UTF8, LB_WINDOWS_1250, LB_ISO_8859_15, LB_WINDOWS_1252 };
struct lb_page* lb_open_encoded(const uint8_t* html, size_t length, const struct lb_preload* scripts, size_t count, uint8_t encoding);
// Run UTF-8 source (at most 524288 UTF-16 code units) on the live
// document, discarding its value. Borrow the span only during this call.
// Return 0 on success, 1 on invalid input and 2 on a script exception.
int lb_execute(struct lb_page*, struct lb_span source);
// Copy validated UTF-8 spans on the page thread. The static page also
// accepts changes between turns. A rejected update preserves all fields.
int lb_identity(struct lb_span agent, struct lb_span platform, const struct lb_span* languages, size_t count);
#ifdef LB_MANUAL_TICK
// Visit the live direct local children in tree order. The callback borrows
// the UTF-8 name only until it returns. Only a fetched document has a
// nonzero resource serial. A false result discards the whole inventory.
enum lb_local_source { LB_BLANK_DOCUMENT, LB_INLINE_DOCUMENT, LB_FETCHED_DOCUMENT };
typedef bool (*lb_local_frame)(void*, uint64_t key, uint32_t source, uint32_t serial, struct lb_span name);
bool lb_local_frames(struct lb_page*, void*, lb_local_frame);

// Set up one direct remote frame. Before opening the document set
// the synchronous sink for a frame URL or a postMessage record. The
// receiver copies its borrowed bytes before returning. Only an open
// carries the content width and height. A reload has an empty span.
// A false return rejects the pending navigation.
enum lb_frame_action { LB_FRAME_OPEN = 1, LB_FRAME_POST = 2, LB_FRAME_RELOAD = 3 };
typedef bool (*lb_frame_sink)(enum lb_frame_action, struct lb_span, uint32_t width, uint32_t height);
void lb_install_frame_sink(lb_frame_sink);
int lb_initialize_frame(void);
int lb_frame_address(struct lb_span frame, struct lb_span parent);
// The parent must still host the original container when its child
// finishes loading. Both endpoints may receive a checked IPC record.
// Calls which deliver messages or finish a load may run script.
bool lb_has_remote_frame(void);
// Input the checked child viewport. On success the output is a
// premultiplied parent image. A visible opening has signed offsets.
struct lb_layer {
    uint32_t width;
    uint32_t height;
    int32_t left;
    int32_t top;
    uint32_t visible;
};
int lb_render_layer(struct lb_page*, uint32_t width, uint32_t height, bool whole, struct lb_layer*, uint8_t*, size_t);
// Paint only to the current live display. Use the engine fallback for a failed
// image. An optional layer carries the same child geometry as lb_render_layer.
// Capacity must equal width * height * 4. Never use this output for capture.
int lb_present(struct lb_page*, uint32_t width, uint32_t height, struct lb_layer*, uint8_t*, size_t);
bool lb_frame_loaded(void);
// Run the isolated child's beforeunload event on its page thread. Reject
// a top-level document or a check that might need to show a prompt.
bool lb_frame_beforeunload(void);
bool lb_deliver_frame(struct lb_span);

// Copy one set of viewport and regional settings on the page thread.
// Borrow both ASCII spans until return. Return 1 without changes on invalid input.
int lb_emulate(uint32_t width, uint32_t height, struct lb_span locale, struct lb_span time_zone);
// Drain committed top-level fragment changes before the latest navigation.
// Fragment modes carry the full address and must never initiate a fetch.
// Copy up to 4096 bytes without a terminator. For fetches, URL modes
// denote cross-origin HTTP. PUSH and REPLACE carry a path and optional query.
// Return 0 with mode NONE and zero length if idle, 1 on bad arguments
// or 3 with required length and mode NONE if the buffer is short.
enum lb_navigation_mode {
    LB_NAVIGATION_NONE, LB_NAVIGATION_PUSH, LB_NAVIGATION_REPLACE,
    LB_NAVIGATION_URL_PUSH, LB_NAVIGATION_URL_REPLACE,
    LB_FRAGMENT_PUSH, LB_FRAGMENT_REPLACE,
};
int lb_take_navigation(struct lb_page*, uint32_t* mode, uint8_t* path, size_t capacity, size_t* written);
// Borrow the URL and browser-filtered referrer until return on the page thread
// before parsing. HTTPS requires a same-origin referrer and the resource
// callback used by lb_https_address. Discard this page on failure.
int lb_address_with_referrer(const uint8_t* address, size_t length, struct lb_span referrer);
// Only a canonical same-document fragment on the live page may push an
// entry. Return 1 for invalid input, 2 for unchanged URL and entry,
// or 3 if the page moved elsewhere and cannot be reused by this host.
int lb_navigate_fragment(struct lb_page*, const uint8_t* address, size_t length);
// Borrow the expected URL during traversal within the live document only.
// Return codes as for lb_navigate_fragment. The signed offset must be nonzero.
int lb_traverse_fragment(struct lb_page*, const uint8_t* address, size_t length, int32_t delta);
// For a browser-accepted top-level HTTPS response. The page needs a
// resource callback and the same initial state and span as lb_address.
int lb_https_address(const uint8_t* address, size_t length);
// Same span and initial state. Only for an HTTP document accepted by
// the browser's relay policy. The page retains the original HTTP origin.
int lb_relayed_address(const uint8_t* address, size_t length);
#endif
int lb_address(const uint8_t* address, size_t length);
// Same output contract as lb_serialize, using the live document title.
int lb_title(struct lb_page* page, uint8_t* output, size_t capacity, size_t* written);

// --requests or --local-page. Read only the open document, its light DOM
// and its window. Live node IDs are meaningful only in this worker. The
// document points to itself. Attribute records (type 2) immediately follow
// their element. Each borrowed string contains UTF-8 bytes for this call.
// Return false to stop. Never reenter the page. Drop partial results on
// failure. All four functions return 0 on success, 1 on invalid arguments.
// Snapshot returns 2 if a callback stopped the traversal.
struct lb_node {
    int64_t id;
    int64_t parent;
    uint16_t type;
    struct lb_span name;
    struct lb_span value;
};
typedef bool (*lb_visit)(void*, const struct lb_node*);
int lb_snapshot(struct lb_page*, void* context, lb_visit);
// Borrowed UTF-8 fields in tree order. The root's parent is -1.
struct lb_accessible {
    int64_t id;
    int64_t parent;
    struct lb_span role;
    struct lb_span name;
    struct lb_span description;
};
typedef bool (*lb_visit_accessible)(void*, const struct lb_accessible*);
int lb_accessibility(struct lb_page*, void* context, lb_visit_accessible);
int lb_versions(struct lb_page*, uint64_t* tree, uint64_t* text);
int lb_counters(struct lb_page*, size_t* nodes, size_t* listeners);
// Cell bytes allocated from blocks including local runs, and total block bytes.
int lb_heap(struct lb_page*, size_t* used, size_t* allocated);
// Collect the open page's heap on its owning thread, between script calls.
int lb_collect_garbage(struct lb_page*);

// --requests or --local-page. With the browser resource service, take up
// to four concurrent same-origin requests in serial order. Documents
// in the static page may also POST using up to 4091 path and query
// bytes. Other requests must use GET. Hold at most
// eight requests including those already taken. Report a path and
// optional query of at most 4096 bytes. Replies may arrive in any order.
// Kind is written only for a nonzero serial. For a script or stylesheet
// supply a successful, complete UTF-8 response of the requested type.
// Reject script and stylesheet redirects before delivery.
// Without that service allow one GET at a time to the fixture routes
// /next (no query) or /stock (item= query of at most 64 bytes).
// With LB_MANUAL_TICK, take and live completions can advance the event
// loop. Check after the final take before polling the network, since a
// timer can abort during that take. State checks and consuming aborted
// serials dispatch no work in this mode. Other builds pump on each call.
// 0 success, 1 invalid input or stale serial. Take returns serial and length
// zero if idle, or 3 with required length if the path buffer is too short.
// Check writes 0 after abort, 1 otherwise. Consume each taken serial once
// with a response (HTTP 200..599, <=16 MiB) or network error, even if
// aborted. Supply UTF-8 for LB_RESPONSE_TEXT and raw application/wasm
// bytes for LB_RESPONSE_WASM, image/png bytes for LB_RESPONSE_PNG and
// UTF-8 application/json for LB_RESPONSE_JSON.
// 204, 205 and 304 require an empty body.
// A malformed response leaves the request available for retry.
// In the static worker role only, pass NULL in place of the document
// after a successful lb_run_dedicated. The caller pumps before Take.
// Serial numbers and responses remain local to this process.
// LB_RESPONSE_LOCATION carries a browser-checked, same-origin path for
// a POST redirect. LibWeb applies the Fetch redirect mode and body rules.
enum lb_response_format { LB_RESPONSE_TEXT, LB_RESPONSE_WASM, LB_RESPONSE_LOCATION, LB_RESPONSE_PNG, LB_RESPONSE_JSON };
enum lb_request_kind { LB_REQUEST_FETCH, LB_REQUEST_STYLE, LB_REQUEST_SCRIPT, LB_REQUEST_POST, LB_INTERCEPT_EXTENSION_READ };
enum lb_post_type { LB_UNTYPED, LB_TEXT_UTF8, LB_OCTETS, LB_JSON, LB_FORM_UTF8 };
// In the static page, copy the posted bytes before calling any other page
// function. A successful borrow can have length zero. Workers cannot post.
bool lb_post_body(struct lb_page*, uint64_t serial, uint8_t* type, struct lb_span* body);
int lb_take_request(struct lb_page*, uint32_t* kind, uint64_t* serial, uint8_t* path, size_t capacity, size_t* written);
int lb_check_request(struct lb_page*, uint64_t serial, int* active);
int lb_response(struct lb_page*, uint64_t serial, unsigned status, unsigned format, const uint8_t* body, size_t length);
int lb_network_error(struct lb_page*, uint64_t serial);

#ifdef LB_MANUAL_TICK
// On the page thread insert up to 4096 UTF-16 units (non-null and
// aligned, key zero) or send a key (units NULL, length zero).
// Unmodified keys are lowercase ASCII, digits, space, CR or BS (down/up only).
// Uppercase letters imply Shift and use raw down, char and up.
// Both select-all phases require 'a' and dispatch with Control.
enum lb_key_action {
    LB_INSERT = 0,
    LB_KEY_RAW_DOWN = 1,
    LB_KEY_DOWN = 2,
    LB_KEY_CHAR = 3,
    LB_KEY_UP = 4,
    LB_SELECT_ALL_DOWN = 5,
    LB_SELECT_ALL_UP = 6,
    LB_PASTE = 7
};
int lb_keyboard(struct lb_page*, uint8_t phase, uint8_t key, uint16_t const* units, size_t length);
// Plain UTF-8 from the focused same-origin selection. Protected fields yield no bytes.
// Caller lends capacity writable bytes. Returns 3 instead of truncating.
int lb_selection(struct lb_page*, uint8_t* output, size_t capacity, size_t* written);
// After an empty take, report milliseconds until the
// next turn, or zero if idle. Returns 1 for a closed page or null output.
int lb_next_wake(struct lb_page*, uint32_t* milliseconds);
#endif

// Pass NULL after a failed open. The window agent lives until process exit.
void lb_close(struct lb_page* page);

#ifdef __cplusplus
}
#endif

#endif
