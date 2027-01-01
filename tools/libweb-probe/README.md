# LibWeb interoperability probe

This standalone experiment tests a C caller against a prebuilt Ladybird
[1f8ec02](https://github.com/LadybirdBrowser/ladybird/tree/1f8ec02e2e85d75e49e53f60400306f667f28ce9)
musl checkout. No product build uses it. Run only the trusted fixtures
in `smoke.c`, `pixels.c`, `requests.c`, `navigation.c`, `scroll.c` or
Manganese's page trial. The probe provides
no sandbox, network service or file service for documents. The
[optional request experiment](requests.md) uses a host-supplied loopback origin
and a host callback to deliver an asynchronous response to Fetch.
Its event loop, origin setup and resource requirements differ from
the default probe below.

## Live Web Audio

In the Manganese static trial, apply its `realtime-audio.patch` and
append [audio.rs](audio.rs) to LibWeb's `realtime_audio_renderer.rs`.
The patch keeps the graph and rate conversion on the page thread.
The mixer holds weak references to the renderers. Suspension stops
that context's clock. With no active contexts there is no audio
deadline. A late poll advances one block and skips missed deadlines.

Call `lb_poll_audio` from the event loop with a 1,920-byte buffer
and a separate millisecond delay. Zero means no existing deadline.
The mixer shortens that delay when it has work. It returns 1 for a
filled block, 0 for no block or -1 for an invalid buffer. Only
`TakeRequest` can receive an `Audio` reply. It contains the request
ID, a nonzero delay and 480 stereo frames of signed little-endian
16-bit PCM at 48 kHz. No handle changes hands. Update both peers
together and run Manganese's `journey.py --case realtime-audio`.
Output policy and access to a sound device belong to the browser.

## Standalone probe

On Threadripper, set `LADYBIRD` to the absolute checkout path. From this
worktree with its scratch directory in place, run

```sh
export TMPDIR="$PWD/.work/tmp"
agent-admit --memory-max 2G --wait 10m -- cpu-slot run --cpus 2 -- \
    tools/libweb-probe/build.sh "$LADYBIRD"
agent-admit --memory-max 2G --wait 10m -- cpu-slot run --cpus 2 -- \
    timeout 15s "$TMPDIR/libweb-probe/smoke"
```

The build reads the pinned TestInlineStyle compilation command with jaq.
It assumes this build's space-free paths and flags, generated headers,
Clang, LLD, bundled fonts and existing release and release-deps directories.
It compiles only the facade and smoke test. The shared object in
`$TMPDIR/libweb-probe` links directly to the Lagom Web, GC, Gfx, IPC, Core,
URL and AK libraries, libstdc++ and musl. The loader also needs their
transitive dependencies. Absolute build paths are embedded in the probe.

Use [probe.h](probe.h) on one thread in a fresh process. Initialization
disables both JITs before creating the agent, installs an event loop and
fonts, and creates an empty 800 by 600 page. The traversable factory sets
up the initial realm for `about:blank`. The probe retains that URL and
opaque origin. It prepares the built-in stylesheets, lays out the initial
document to measure fonts and resolves `document` and
`performance.interactionCount` in a fixed script. The counter must start
at zero. Creating the window's timing state draws a random interaction
ID. Seeding the generator alone left the first mouse move dependent on
the process ID and a fresh entropy request in the confined fixture. The
script creates no globals, DOM nodes or input events.

Each HTML or script input is limited to 1 MiB of UTF-8. The document and
traversable are GC roots through close. The smoke test checks the exact
serialized tree before the first caller script, then expects width 27,
`true:live:43` and serialized HTML with the doctype and changed text.
It checks invalid input, a non-string completion, a short buffer and use
after close.

The mouse check sends primary button events through the page's move,
press and release handlers. It inspects trusted events, including a
canceled press, a move with the button down and the resulting click.
The target includes (51,41) and excludes (120,40). The protocol adapter
must reject unsupported coordinates, invalid counts and unmatched
transitions. The API has no modifiers, secondary buttons or pointer
capture controls.

Closing destroys the traversable and releases both roots. The window agent
lives until process exit. Ladybird's `shut_down_agent` rejects window agents.
The page event loop is not pumped. This test does not cover navigation,
async completion or cancellation. Fontconfig can report a missing default
configuration even when the bundled fonts load successfully.

The standalone smoke trace showed host file opens including fonts and cgroup
metadata, two memfds, one thread clone, and executable file mappings. No
anonymous executable mapping, executable mprotect or connect was observed.
This does not establish that page operations fit a confined host.

In a separate system-allocator build at the same pin, a smoke run under
`strace -f -k` attributed 25 getrandom calls, 33 open or openat calls,
two memfd creations and one thread clone to `lb_initialize`. The loader
also opened files before initialization. No further calls in these groups
or connect calls appeared after initialization for this fixture. Other
fonts, scripts or interfaces can still require resources on first use.
The bootstrap cannot satisfy future random number requests or reseeds.

The page setup follows Ladybird's `Tests/LibWeb/TestInlineStyle.cpp` and
includes its `TestPageClient.h` directly. See [the upstream license](LICENSE.ladybird).

## Optional software raster

The extra build reads the pinned ConnectionFromWebContent compilation
command and links the existing compositor service and Rust core archives.
It also needs the release build's Skia, ANGLE, Vulkan and font dependencies.
Run both checks in separate processes under the same admission limits.

```sh
agent-admit --memory-max 2G --wait 30m -- cpu-slot run --cpus 2 -- \
    tools/libweb-probe/build.sh "$LADYBIRD" --pixels
agent-admit --memory-max 2G --wait 30m -- cpu-slot run --cpus 2 -- \
    timeout 15s "$TMPDIR/libweb-probe/smoke"
agent-admit --memory-max 2G --wait 30m -- cpu-slot run --cpus 2 -- \
    timeout 20s "$TMPDIR/libweb-probe/pixels"
```

`libweb-probe-pixels.so` adds `lb_render` to the original ABI. Each call
records the current document's display list after layout. The public
raster API sends that recording to Ladybird's compositor over private
paired IPC. A local thread runs its event loop with a null GPU context,
selecting software rendering. The caller waits for the ordered
synchronization reply, shuts down the channel and joins the thread before
copying the shared BGRA bitmap into 1,920,000 bytes of premultiplied RGBA.
The compositor posts this raster without an individual success reply.
The test checks actual pixels before and after a DOM mutation.

The box grows from 32 to 64 pixels wide. The samples at (8, 9) and
(40, 9) change to (5, 172, 222, 255), while (8, 32) stays at
(20, 40, 60, 255). The test also checks invalid handles and buffers,
including every byte of an undersized destination. Use an external
timeout. The synchronous IPC wait and thread join have no local deadline.

One traced two-frame run on Threadripper had seven thread clones, six
memfd creations and two Unix socket pairs across the process lifetime.
No connect call, GPU device open, child exec, anonymous executable mapping
or executable mprotect was observed. The pixel library was 17.4 MiB versus
102 KiB for the default probe. This path would require the host to account
for IPC, threads, shared memory and the extra linked libraries even with
CPU-only rasterization.

### Synchronous playback boundary at 1f8ec02

The public APIs at this pin cannot replay the page directly into a local
bitmap. The first gap is access to the recorded frame. LibWeb's
`Painting/DisplayListRecording.h` gives the host a structural epoch,
cache mode and flight status. Rust keeps the commands, visual context tree
and resources in the private painting module. The publish callback in
`Layout/LayoutRustFFI.h` lets the host render SVG images only.

LibCompositing's `display_list/replay.rs` exposes `replay_display_list`,
but the host lacks the frame inputs to call it. In LibWeb's
`Rust/src/painting/rasterize.rs`, `render_state_rasterize_last_recording`
requires a live compositor transport, shares the display list and posts
`RasterizeDisplayListWithoutReply`. The synchronous image call also uses
that transport and draws an image rather than the document.

## Local replay experiment

`--local-pixels` requires a separate, experimental build of the pinned
LibWeb. Append [local.rs](local.rs) as a private module at the end of
`Libraries/LibWeb/Rust/src/painting/rasterize.rs` in a disposable overlay.
Append [canvas-surfaces.rs](canvas-surfaces.rs) to
`Libraries/LibCompositing/Rust/src/display_list/canvas_2d_replay.rs`
in the same overlay. Only the static host registers surfaces.
Rebuild the shared library with the same configuration as the system
allocator build and export `lb_local_raster_frame`. Stage that library
under both `liblagom-web.so.0` and `liblagom-web.so` in `$TMPDIR/libweb-variant`.
Keep the pinned checkout unchanged. The build script links directly to
the staged library and searches that directory first at runtime.

Use a separate scratch directory for this variant. Both pixel modes
produce `libweb-probe-pixels.so` and the same test executables.

```sh
export TMPDIR="$PWD/.work/tmp/local-raster"
agent-admit --memory-max 2G --wait 30m -- cpu-slot run --cpus 2 -- \
    tools/libweb-probe/build.sh "$LADYBIRD" --local-pixels
agent-admit --memory-max 2G --wait 30m -- cpu-slot run --cpus 2 -- \
    timeout 15s "$TMPDIR/libweb-probe/smoke"
agent-admit --memory-max 2G --wait 30m -- cpu-slot run --cpus 2 -- \
    timeout 20s "$TMPDIR/libweb-probe/pixels" --text
```

The local entry point takes the recording under the document's read
scope. It uses LibCompositing's `DisplayListStorage::recorded` and
`replay_display_list` with the recording's visual context tree and root
group color. [local-raster.cpp](local-raster.cpp) supplies Skia's painter
over an ordinary CPU bitmap. Each font comes from the recording and is
retained by the painter's font table for that frame. A recorded bitmap
contributes its live frame under the original resource ID. Missing
fonts or frames, image filters, vector images, video, canvases and
composited child contexts cause replay to fail before copying pixels.
This is a synchronous, unscrolled viewport test with no animation clock.

`pixels --text` adds white SerenitySans text to the box, counts the solid
white pixels inside it, checks a control outside it, then removes the
text and verifies the ink disappears. Both pixel modes support this check.

On Threadripper with the system allocator, both paths produced 163 solid
white pixels for “Hello” and zero after removal. The local two-frame
and four-frame runs each opened no socket pair, made no connect call
and created two memfds during initialization. The first recording with the unmodified
upstream scheduling path started a LibWeb thread that requested 16 random bytes for Rust hash
maps. The local variant now rasterizes an empty document at startup
so that initialization finishes before page input. This still requires
synchronization with the recording thread. These traces cover the
standalone fixtures only.

## Combined host fixture

Manganese's `oracle/harness/engine-page/replay.sh` builds a local
variant of the pinned library with the entry point above. It uses
the existing synchronous recording path from LibWeb's tests and
defers creating opaque cookie origins until a caller needs one.
The facade sets `LIBGC_MARKER_THREADS=1` before creating the VM. In
the matching LibGC overlay this also runs pending block reclamation
on the calling thread. A confined renderer cannot spawn the upstream
decommit worker on its first large collection. Build and use both
libraries together when testing that path in Manganese.
Keep the resulting `libweb-variant` under the same `TMPDIR` as
`libweb-probe`. With that scratch directory, run the same build as
for local pixels with `--local-page`. The output is
`libweb-probe-local-page.so`. Run `smoke`, `requests`, `navigation`,
`scroll`, `pixels` and `pixels --text` under the same limits.

[navigation.rs](navigation.rs) runs inside the bindings crate. It sets
the document state to loading before parsing HTTP input. LibWeb delivers
DOMContentLoaded and load. The script entry point uses the normal
classic script completion. Plain objects and JavaScript maps expose
enumerable own string keys and data values. A map's entries live in
internal slots. A map with only entries therefore copies as `{}`.
Dense arrays expose their own indexed data values in order.
Each of these objects can contain other collections. The
callback borrows one field at a time in depth-first order.
`LB_END` closes each nested collection. A successful return
closes the root. Match the protocol limits of 64 levels and
16,384 values, including the root. A repeated object on separate
branches is copied twice. A cycle, hole, accessor or proxy stops
the walk. Reading an array never invokes an inherited getter.
Any failure discards the whole result. Source must be well-formed UTF-8.
Returned strings and keys preserve individual UTF-16 code units.

[inspect-page.cpp](inspect-page.cpp) visits connected nodes in light DOM
order. It reports window and node listeners. A change to LibWeb's tree or
character data counter invalidates an observation. The test has no
ordered edit journal. Heap counts include allocated cells in local runs.
Block bytes exclude external allocations and virtual reservations.
Publish the SVG and MathML sheets during startup. Their first use
needs entropy, which is unavailable after confinement. A select
control can pull in SVG for its built-in arrow. WPT's `Attr-prefix`
loads both sheets in a single document.

[services.rs](services.rs) runs inside LibWeb's Storage binding in
the combined experimental build. The host can install a synchronous
callback before opening a document. Document cookies, Web Storage,
extension requests and Web Locks share it. Only sessionStorage sets
the request's `session_storage` field to one. Both storage areas
keep UTF-16 values and the same serial and attachment rules. The
browser chooses the tab and origin. Rebuild both sides of the
experimental C interface together after changing the request. See
[probe.h](probe.h) for the callback lifetime and error table. The
`navigation` check exercises missing keys, denial, quota errors, invalid
output, null and duplicate installation, isolated surrogates, named
reads and key enumeration, including denied operations. Run it manually with the other optional
donor checks above. It also checks the marker count, style thread
count and MathML's font family. Start it with `LIBGC_MARKER_THREADS=3`
and `LIBWEB_STYLE_THREADS=4`. The facade selects one thread for each
pass and disables both JITs before the VM starts. LibWeb normally
counts three quarters of the available CPUs, including the caller.
At three CPUs that starts the first helper. The confined renderer
requires style and layout to stay on the calling thread regardless
of CPU affinity. The standalone test has no syscall filter.
The [paired browser tests](https://github.com/laputa-systems/manganese/tree/8005ba20/oracle/harness/engine-page#renderer-limits)
exercise the first large collection under the actual page filter and
supply the bindings hook in `services.patch` that uses `for_wrapper`.
For the time of stylesheet publication, use the browser to load
`dom/nodes/Attr-prefix.html` from the pinned WPT tree. The normal
workspace checks need no Ladybird build.

### Static page experiment

The static client's `LB_IMAGE` maps to `Destination::Image` in the
[page protocol](../../crates/web-protocol/src/lib.rs). Only a pending
document commit can issue this request. The host checks the URL,
status and MIME type. Resource paths still disallow queries. A binary
body travels in the same sealed attachment as other resources.

An absolute HTTP or HTTPS image URL from the parser reports a
refused cross-origin request. The host can then tell the debugger
which request was blocked. The hook strips the fragment and keeps
the query. It skips the entire URL if it includes credentials or if
the serialized address exceeds 4,096 bytes. It cannot accept a body.
The page always fails the image and the browser must independently enforce
the origin boundary before preparing headers or contacting a peer.
Both static `requests` runs check the rejected bytes for an HTTPS
URL with a query and fragment and a 4,096-byte HTTP URL on another
loopback port. Neither a 4,097-byte address nor a URL with a username
reaches the hook.
Seven same-origin requests supply truncated JPEG, WebP, GIF, BMP, ICO
and JPEG XL files and an unknown signature. Only the six recognized
formats reach an installed decoder. All eleven images finish with no
intrinsic width.
The first layout also requests a CSS background. The embedded page
drains the resulting tasks before closing parser requests, while the
browser can still authorize the fetch against the active commit.

The host checks the MIME type against the body. The resource callback
carries only bytes, so the facade restores the type for those six formats,
PNG and SVG. An XML declaration alone cannot establish an SVG root.
The embedding host must validate the document and restrict subresources
before rendering. Unknown signatures fail the request. The page calls
the installed Rust decoder synchronously
and lends it the encoded bytes. A successful call transfers a local,
size-sealed pixel file. The facade maps it as straight RGBA and hands
one owned frame to [LibWeb's local binding](local-image.rs). The
binding keeps the request rooted until the queued completion runs.
The recording retains the frame while the CPU painter registers it.
The local pixel file never travels on a page socket. Missing, rejected
or undecodable resources still prevent both screenshot paths. A new
process starts with a fresh document and no registrations.

Manganese's `oracle/harness/engine-page/replay.sh --static` appends
`local-image.rs` to LibWeb's `decoded_image_data.rs` before applying
`image.patch`. Setting `PROBE` to this directory selects both halves
of the interface. The standalone C request checks reject missing,
duplicate and late registration. Run Manganese's `journey.py --case png`
with the resulting browser to test real PNG and indexed pixels, bad
bytes, MIME mismatches and missing responses. Use `--case jpeg-image`
for a baseline JPEG and a solid reference frame. Vanadium's Cargo
tests alone do not build the donor bindings.

On Threadripper use the same system-allocator checkout and wrappers as
for local replay. This Linux build uses GNU patch (verified with 2.8.1)
to apply the test client change with no fuzz. `sh tools/libweb-probe/build.sh "$LADYBIRD" --static-page`
produces `$TMPDIR/libweb-static/libweb-probe.a` for the Manganese link.
This archive contains the facade, inspection, request and CPU raster
objects. Manganese supplies the modified donor libraries and runs the C
tests against the same linker inputs as the browser. Keep this archive
out of both production builds. On Ctrl-C the foreground group stops.
The script discards the private build directory, reports the interruption
on stderr and exits by SIGINT (130). The most recent complete archive
survives. Let cleanup finish and rerun. The separate `lifetime.o` is a
test executable's entry point. It never enters the archive. Rebuild
before using either output if the command fails.

The font provider must recognize `resource://manganese/fonts` and use
the two typefaces in the executable. Only the page role starts with
`MANGANESE_PAGE_TABLES=1` and `LIBGC_PRIMITIVE_STORAGE_CAGE_GIB=16`.
The former selects the static LibGC metadata reservations before
`main`. Without them `lb_initialize` returns an error before it creates
a VM. Otherwise the network worker would start above its address limit.
These flags do not confer access to files, sockets or executable memory.

Only the static archive uses the local frame clock. The page starts
visible and the [test client](client.patch) owns the input queue.
Before each request check the page fires expired LibCore timers and
offers a rendering opportunity if at least 1/60 second has elapsed.
The donor loop dispatches callbacks and microtasks on the page thread.
This requires Manganese's synchronous rendering and timer patches.
The client records frame requests. Mouse and wheel events still go
through synchronous page calls. An empty take can now return a
[relative wake delay](../../crates/web-protocol/src/lib.rs) instead of
idle. Core events, ready tasks, microtasks and a pending abort need
another turn promptly. Otherwise the nearest timer or requested frame
determines the delay. A rendering opportunity consumes the current
frame request before running callbacks so a nested request survives.
On the static page, ask the task queue which tasks can run before
pumping the loop or requesting another turn. A paused queue alone must
not request a wake. The shared facade lacks this private queue method
and has no wake query.

The browser can defer the turn. It owns the clock and discards the
deadline with the document. The wake packet is only a reply to the
matching request check. It cannot carry an attachment or authorize
a transfer. The [browser tests](https://github.com/laputa-systems/manganese/blob/main/oracle/harness/engine-page/journey.py)
cover a timer-driven abort and two successive requests without
intervening DevTools commands. The [facade test](requests.c) checks
invalid handles, abort notification, a single animation callback
and two competing timers. The 30 ms alarm must take precedence
over the 400 ms alarm. Clearing the short alarm must release its
deadline. After both are cleared, a longer internal timer may still
be pending. No wake within 400 ms should remain.
Manganese's [static test runner](https://github.com/laputa-systems/manganese/blob/main/oracle/harness/engine-page/check-static.sh)
compiles `requests.c` with `-DLB_MANUAL_TICK` and runs it against
the same archives it sends to the browser linker. The shared
library and its C test omit this interface.

The browser supplies random words from a per-page generator seeded
before confinement. Link [standalone-random.c](standalone-random.c)
only in standalone tests. Those fixtures have no browser to seed them.
The archive check rejects any definition of a host import. In
standalone tests entropy failure exits with 1. The render stack guard
exits with 73, the same status as the browser's page role. Both exit
without running destructors on a borrowed VM stack.

Run `navigation --tree-wide` and `navigation --tree-deep` against
the static facade with an 8 MiB stack. Both must lay out 768 sibling
elements in a single publication. The second reparents those same
elements into a chain in one turn. Its next layout read must terminate
the process with 73. A normal return, timeout or signal fails the test.

The static [navigation test](navigation.c) runs ordered preloads
with `--scripts`. The host validates the sealed source and owns its
UTF-8 copy through `lb_open_with_scripts`. The facade borrows all
spans for that call and validates them together before changing the
document. The limits are 128 preloads and 524288 UTF-16 code units
across them. A malformed second span used to leave the first script's
effects and prevent a valid open. The test rejects that batch, an
extra script and an extra code unit. It then opens at both limits.
LibWeb runs the scripts before parsing and preserves a microtask
and the next script after an exception.

The static host can also pass a prescanned encoding to
`lb_open_encoded`. Only the HTML bytes use that encoding. The original
entry points and all preloads still require valid UTF-8. The
`--windows-1250`, `--windows-1252` and `--iso-8859-15` navigation checks decode the same
two non-ASCII bytes differently. They verify the encoding both before
parsing and in the parsed document. The decoded-string parser needs the
label explicitly because the ordinary HTML string entry point selects
UTF-8 again.

The static facade takes a world number with each source span. Zero
selects the page. Slots 1 through 32 use LibWeb's wrapper worlds as
in [the donor's content script loader](https://github.com/LadybirdBrowser/ladybird/blob/1f8ec02e2e85d75e49e53f60400306f667f28ce9/Libraries/LibWeb/WebExtensions/ContentScripts.cpp).
The browser assigns one slot per isolated extension and matches the
committed URL. The page gets neither a filesystem path nor extension
permissions. The script test shares a document event across two
isolated worlds, checks that scripts in one world share globals and
wrapper properties and verifies that the page and the other world
cannot see them. Slot 33 invalidates the whole batch.

For locks shared across page processes see [Web Locks](#web-locks).

For an installed extension document, the static browser may pass an
exact `chrome-extension://` URL with a 32-character extension ID.
This requires the browser's LibURL overlay for Chrome tuple origins.
The facade checks the host alphabet and rejects opaque origins,
credentials and ports. The browser selects the extension and document.
It must check every requested asset against that same package.

The facade installs an enforced policy before parsing. Scripts and
style sheets must come from that origin. The resource callback accepts
them during initial loading, including dependencies requested by
a module. It does not check which element initiated a request.
After initial loading the facade refuses new extension requests.
No HTTP or image request from the extension can take the normal
page loader. Use `navigation --extension` with the static build to
check the origin, blocked inline and late scripts, a packaged module
import, a classic script and a measured CSS width.

For a packaged extension document the browser supplies the first
main-world preload. If it returns a function, the facade calls that
function with private callbacks and the world number. Storage reads by string key or
sends one JSON object for an atomic update. Two argument-free calls
request the active tab list or open the installed options page. These
operations share the storage serial and byte budget. Only this preload
receives these three callbacks. The browser must authorize the current document
on every request, choose the storage area, apply any active tab grant
and select the options URL. The renderer supplies no package, tab ID
or address. The same check exercises a missing key, exact UTF-16 writes,
reads, both action callbacks, denial and a second preload whose return
value must be ignored.

The fourth callback posts a message. The first preload in each
isolated extension world receives only this capability and its own
slot. It may return a function for dispatch. The facade keeps a
separate GC root per receiver until `lb_clear_extension`. An isolated
injection alone never installs a receiver in the web page's main
world. Run `navigation --extension-route`
to check two scripts in the same world, dispatch after load and
refusal of a reply to a different slot or the web page itself.

A matching `externally_connectable` declaration lets the browser
send `EnableExternal` before commit. On HTTP(S), the renderer then
prepends its own `LB_EXTERNAL_WORLD` installer. Only the first
preload may use this value. It receives the posting function,
without storage, active-tab or options functions. Replies use
slot zero. Ports and broadcasts are unavailable on this path.
Run `navigation --external-message` for the pre-parse check.

The host selects an authorized destination for the sending document.
A `DispatchExternal` packet carries the positive tab number and
committed URL together as a `WebsiteSender`. Neither comes from
the caller's JSON or the message serial. The static worker
receives these through `lb_external_message`. Run
`navigation --extension-worker` for the worker dispatch check and
the paired Manganese `extension-external` case for the full round trip.

The browser selects a worker for that slot from its own record of
injections at commit. Only the browser can send a
[sealed worker entry](../../crates/web-protocol/src/worker.rs).
`lb_run_extension` installs the worker's script and object policy
before the private API preload and module run. Only the browser
can send tag 158 for a manifest granting `wasm-unsafe-eval`.
Tag 86 keeps Wasm compilation disabled. Both policies restrict
scripts to the installed origin and deny string evaluation and
objects. Rebuild both sides for the new `allow_wasm` argument.
The module
map accepts the supplied entry once. Imports, client registration
from a page and network loads are unavailable in this role.
`navigation --extension-worker` checks startup, activation, two
messages and receiver teardown. The browser supplies a tab number
for a top-level content script or options page and zero for a popup.
Only the browser sets that sender field. The callback
gets a positive integer or `undefined`. The JSON payload cannot
select the sender or grant access to a tab. A one-shot message carries a JSON value.
A zero-length reply closes the request.
The queue holds at most 16 messages. Each takes up to 4096 bytes
except for isolated functions, which can take up to 8192 bytes
including the serialized arguments. Reset the output serial to zero
before every call to `lb_take_extension` and pass the buffer capacity.
If the returned size exceeds it, the message stays queued and the
outputs stay untouched. Retry with sufficient space.
The browser assigns new serials at the worker and associates each
reply with the original document, world and serial.

The same receiver carries named ports. Deliver a UTF-8 name with
`LB_CONNECT` to an activated worker. Later sends carry JSON with
`LB_POST` or an empty span with `LB_DISCONNECT`. The worker tab
field can appear only on the connect or a one-shot request. A
document cannot receive a connect. An empty port name and a
disconnect have different tags. On output, interpret `kind` as an
`lb_extension_kind` only when the script target is zero. The host
must bind each serial to its document, world and worker lifetime
and must drop that binding when either end closes.

For an installed worker, `lb_take_extension` kinds 16, 17 and 18
request the list of offscreen contexts, creation and closure.
Only creation carries text, the extension document URL. These
operations have no tab number. Wire tags 130 through 132 carry
the worker serial. The host checks permission and resolves the
URL within the active package. Reply with `ExtensionResult` using
the same serial. An empty string rejects the request. Use
`navigation --extension-worker` and Manganese's
`journey.py --case extension-offscreen` to test both boundaries.

For optional HTTPS hosts, kinds 24, 25 and 26 check, request and
remove access. Tags 159, 160 and 161 each carry one pattern such as
`https://notes.example/*` or `https://*/*`. A host can have up to 253
ASCII bytes with at most 63 per label. Slot and tab must be zero.
The browser checks the sender and manifest, resolves the pattern and
answers the same serial with a JSON boolean. A worker may only check
and remove. A grant requires an active package document, recent input
observed by the browser and a separate confirmation. An isolated
world cannot obtain access through these calls. Exercise the routes
with `navigation --extension`, `--extension-worker` and
`--extension-route`.

For a clipboard request, kind 21 carries plain UTF-8 text from
a nonzero isolated world. Tag 145 keeps the caller's slot and
serial. The byte limit is 4,096. The only permitted control
characters are CR, LF and tab. The browser checks the extension
grant and the active document, obtains consent and replies on
the same channel with a JSON boolean. The page has no access
to the window system. Exercise the route with
`navigation --extension-route`.

For a basic notification, kind 20 carries a title, a message and an
extension icon URL separated by LF. Only a worker can use this call.
Slot and tab are both zero. Wire tag 144 sends the fields separately
with a nonzero worker serial and no attachment. The title and message
take up to 128 and 1,024 UTF-8 bytes respectively, with no control
characters. The entire call including both separators must fit in
4,096 bytes. The browser checks the installed worker identity, its
notifications permission and the icon in its manifest. An
`ExtensionResult` carries a JSON string ID on success. An empty
reply rejects the call. The renderer cannot supply an ID, choose
another package or request an external image fetch. Exercise the
facade with `navigation --extension-worker`.

For a worker download, kind 19 carries a basename, one LF and
a local extension blob URL. Tag 133 encodes the pair separately.
The browser must check the downloads grant and match the URL to
the package before sending `ReadExtensionBlob` (134) to its
hidden document. `lb_read_extension_blob` reads only a live Blob
owned by that document's settings object. Return its bytes in
`ExtensionBlob` (135), including zero bytes for an empty file,
or report a resource failure. The cap is 16 MiB. The engine
neither chooses a directory nor writes the file.

For the installed worker, `SetOffscreenClient` (136) replaces or
clears the live window snapshot. Its document identifier and URL
come from the browser. A worker may send a sealed structured clone
in `ClientPost` (137), with a limit of 16 MiB. Only the host chooses
the recipient. Drop a post if its original document has gone away.
`DeliverClient` (138) gives the recipient the browser's worker URL
and clone. `lb_client_message` checks a canonical same-origin
extension URL and lends the document's settings object to the
receiver for the call. Replies on the transferred port use the
ordinary worker message limit. Keep that channel private to the
sending worker and document. Run `navigation --extension-worker`
and the paired `downloads.py --onefile` check with the installed
helper and a transferred buffer.

An installed worker may fetch a script from its own package or
ask for an HTTP(S) resource. The renderer passes the full URL
without its fragment to the host in a Fetch request. The host
chooses the immutable package bytes or checks the current
origin grant and fetches a PNG without credentials. It checks
liveness and permission again before sending the body. A PNG
response (139) carries encoded bytes. The application can save
the original file even if a decoder rejects it. The synthetic
response to the authorized worker names only that extension
origin in Access-Control-Allow-Origin. Ordinary page fetches
use the existing origin checks. Run `navigation --extension-worker`
and the paired `extension-assets` test for both paths.

A browser-approved JSON response uses tag 142 and `LB_RESPONSE_JSON`.
The worker receives the `application/json` MIME type. The host validates
UTF-8, the sealed length and the outstanding Fetch before delivery.
The receiver parses JSON, so a syntax error rejects the worker's
`response.json()` operation. The static worker test rejects invalid UTF-8
without consuming the request and reads the replacement object's ID.

For HTTPS JSON that the browser grants to an installed worker, the
local response names the exact extension origin and permits Fetch
credentials mode `include`. The mode changes which response headers
the worker checks even when the browser sent no credentials.
The host continues to send a credential-free GET. A PNG response in
that mode still fails the worker's check. Ordinary pages do not receive
either grant.

An extension worker's HTTPS GET with an Authorization header has a
separate local path. The worker handles the single-header preflight
for this path. It sends only the URL and serial with
`LB_INTERCEPT_EXTENSION_READ` (wire tag 143). The host must verify
the installed worker and its HTTPS origin grant. It can return a
locally fulfilled JSON 200 or a network error. Absence of a local
reply, including a request to continue, must fail without opening
a connection. No header value leaves the worker. The static test
checks a fulfilled read, a network error, refused PNG and 404
responses, and an unsupported custom header. This supports local
extension fixtures. Remote authenticated reads remain out of scope.

The host can send an activated extension worker `SentHeaders`
with a positive tab number and up to 4096 bytes of request details.
`lb_notify_headers` borrows this browser-built record for one
notification. It has no response channel. The host owns observation
grants and header selection. Run `navigation --extension-worker`
for inactive, invalid and live calls, then the paired Manganese
`extension-headers` case for matching and delivery.

The worker can ask for a named alarm (22) or supply a delay, period
and name (23). Only the browser owns the schedule and checks the
installed extension's grant. It can start a fresh worker after idle
termination and deliver `AlarmFired` through `lb_notify_alarm`. The
event borrows up to 4096 bytes of UTF-8 JSON for one synchronous call
and has no sender tab. Rebuild both sides of the worker protocol.
Run `navigation --extension-worker` for routing and the Manganese
`worker-alarms` journey for permission, replacement and wakeup.

The browser resolves a declared shortcut against the selected tab
and sends `ExtensionCommand` (150) to the installed worker. Rebuild
both protocol endpoints together. `lb_notify_command` borrows the
command name (1 to 64 ASCII letters, digits, underscores or hyphens)
for the call. It delivers the name, tab and window with the status
`command`. Both IDs must fit positive signed 32-bit integers.

An activated extension worker accepts `lb_notify_tab`. Only the
browser can send `ExtensionTab` (98) with a tab number, a window
number and loading, complete or removed. Both numbers must fit
positive signed 32-bit integers. The receiver gets these fields
apart from runtime requests and script results. This path has
neither a message serial nor a reply. The worker test covers all
three transitions, invalid fields and delivery outside activation.

An installed worker can also request a script with a positive target
tab number. The worker supplies a file name or a serialized function,
never a package ID or a world slot. The browser must authorize the
package, grant and live target for each call, resolve a file from
its snapshot and bind the package to a slot on that document.
For files, separate requests distinguish the default isolated
world, all frames in isolated worlds and the main world of the top
frame. The browser must reject unsupported scopes before executing
any code. A serialized function always targets the isolated world.
Only wire tag 93 can carry the larger function. File names, replies,
port traffic and other messages keep their existing limits.
The worker check exercises both limits, including multibyte UTF-8
and a short output buffer.
`lb_install_extension` accepts the first installer in an empty slot.
`lb_inspect_extension` evaluates in an extension slot with a fresh
nonzero ID. For a pending Promise, use the same poll and cancel
operations and per-page limit as `lb_await`. The original request
identifies that root even when the worker serial differs. Inspector
commands cannot select these slots. The browser returns a copy by
value on `ExtensionResult`, keyed by the worker's own request serial.
`lb_extension_result` marks this dispatch as a reply even when the
same serial also identifies a runtime message. Empty data denotes
failure. The route and worker checks cover late installation, slot
ownership, both script forms, a result and a rejection.

An installed worker uses that same serial sequence for tab-specific
action calls. A nonzero tab and a kind from 5 through 10 in
`lb_take_extension` request the title, badge text or badge background.
[TabAction](../../crates/web-protocol/src/worker.rs) carries the
getter or setter and its value. An eight-digit hex color at the
facade becomes four RGBA bytes on the wire. The host checks the live
tab and installed action. A successful setter receives JSON null, a
getter receives a JSON string or color tuple, and denial is empty.
Tab lookup uses kind 11 with an empty argument. The browser resolves
the tab independently of any popup and filters the returned object
using the caller's current grant. A missing tab rejects the request.

Kinds 12 and 13 list tabs and open a package page. They take no
target and only the open request carries text. Kinds 14 and 15
select a tab or focus a window. The numeric field then identifies
a tab or a window respectively. These operations use the worker's
request sequence and settle through the same result channel.
Only the browser can admit a new page or change selection.

A worker's `LB_BROADCAST` goes through the host to its own installed
documents. A document receives it only at slot zero and answers with
`LB_DOCUMENT_REPLY`. These do not carry a sender tab. The browser
numbers deliveries independently from calls on the return path.
It settles the worker's request with the first answer or rejects it
if the document closes without responding.

A worker with a listener that declines to reply emits
`LB_UNANSWERED`. This one-shot outcome has no body. Only the browser
can return it to the document, with the original slot and serial.
An empty `LB_MESSAGE` still signals a failed route or response.
The route and installed-worker probes exercise both directions.

When a packaged document calls `window.close()`, the facade reports
a closing root once via `lb_take_popup_close`. Only the host can
identify a current extension popup and accept the request. This
notification carries no caller-supplied target. The packaged-page
control checks that a second poll does not repeat the close.

After commit, `lb_create_world` accepts only unused slots.
`lb_inspect_world` evaluates on the same document with a separate
global and DOM wrappers. It requires a created inspector slot.
The script test rejects duplicate creation, evaluation before
creation and attempts to inspect preloaded extension slots. A
rejected operation never runs the supplied code. The browser
keeps context IDs and names outside the page.

The facade installs each document in a fresh page. Before any
preload can run it puts the document URL and origin on that page's
active history entry and initializes the Navigation API from this
one entry. Previously a read of `navigation.currentEntry` in the
React 17 TodoMVC application stopped the renderer. `--scripts`
reproduced the assertion from a preload. It now checks that the
same object survives parsing at index zero, with the right URL,
one Navigation API entry and a history length of one. Cross-document
navigation still belongs to the host. This covers the initial entry
only.

`lb_execute` on an open page distinguishes an exception from invalid
input and discards the completion value. An object with an observable
string conversion checks that the call never reads it as text.
A take can invoke a timer or animation callback. Cookie and storage
exchanges during that turn use the same parent ID and serial checks
as direct execution.

The [static browser checks](https://github.com/laputa-systems/manganese/blob/f9f7ecf8/oracle/harness/engine-page/check-static.sh#L34)
run `navigation --opaque` with the page environment. Opening a
hostless data document must preserve its URL and opaque origin.
Its current entry is null and its exposed entry list stays empty.
Asking LibURL for the serialized host before checking the scheme
tripped its missing-host assertion during the storage and crawler
journeys. Only the HTTP branch needs a host.

The static navigation test must reject missing tables. Run
`navigation --frame` and `navigation --missing-image` in separate
processes with the page environment. The client rejects a sandboxed
`srcdoc` navigation and reports the document as unsupported. The
positive script run reads the body and URL of an unsandboxed child.
LibWeb needs an initialized resource loader even to reject a CSS
image. The host installs no request client. A failed image still
allows DOM reads. Both tests must reject viewport and full-document
screenshots. A window still needs a usable page when an image fails.
Only `ToPage::Present` may use `lb_present` to paint that viewport
with LibWeb's missing-image behavior. Use it for both parts of a
composited window. The caller must keep those bytes out of screenshot
replies. A rejected navigation still blocks presentation. The test
repeats after removing the iframe or style, checks that painting did
not clear the capture failure and rejects title reads after close. The image flag belongs to the process. The worker can
open only one page and exits after teardown. [Manganese runs both cases](https://github.com/laputa-systems/manganese/blob/59191dac/oracle/harness/engine-page/check-static.sh).

With the page environment, navigation, smoke (with `LB_REQUESTS`), requests, scroll
and both pixel cases passed in an empty root with only the test ELF,
proc and devices. The text case had 163 white glyph pixels, as in the
shared-library run. The JS compiler was absent from the link map. The
Wasm compiler was linked and disabled. These are interpreter fixtures.
See the browser's [isolated test runner](https://github.com/laputa-systems/manganese/blob/main/oracle/harness/engine-page/check-static.sh)
for the environment, negative invocation and link order.

[The lifetime test](lifetime.cpp) checks the two table addresses before
the VM starts. It also exercises Stop before opening a document, Stop
with a transfer in progress and refusal to reuse the worker. It requests
young and full collections while an XHR is pending. The script keeps
no reference to that request after sending it. A separate pair checks
abort before and after the browser takes the transfer, followed by
a late response. The host consumes an aborted serial exactly once,
with no script delivery. A second answer must fail. Finish two of
four new requests out of order across collections. Count both the
queued and the taken request still in the facade before Stop and
require zero afterwards. Omitting cleanup in a test build left two
slots and failed the check. A deferred callback must remain queued
while the host checks and consumes the aborted serial. Pumping the
event loop on a check failed this test.
The heap's own counters must show both collection types. The same page must retain a
DOM node and its title, trace old-to-young stores, enumerate a weak-map
value reached through a second map and deliver the response and its
microtask. The test forces collection on allocation within one script
to check same-job WeakRef retention.

The test queues a task while execution is paused, verifies that the
wake hint no longer asks for an immediate turn, then resumes execution.
A chain of 97 microtasks posts work back to the core event queue. On
Threadripper this took four calls across the 32-round pump limit in
each of twelve runs. The test allows up to eight calls and requires a
prompt wake while work remains. The one-request version recorded
35 collections including five young collections. Five runs with four
requests recorded 37 collections including six young collections. The earlier queue check requested
a one-millisecond wake despite the pause.

With the original LibJS a finalization target used as its own unregister
token survived after the plain target cleared. A dead token alone could
also stay alive through a registration whose target remained live.
Use Manganese's [weak-token patch](https://github.com/laputa-systems/manganese/blob/main/oracle/harness/engine-page/weak-tokens.patch)
with this test. It checks the indexed path with repeated symbol and
object tokens and cancellation between collection and cleanup. Only
the separate shell tests collection with moving cells. A host frame
can hold borrowed cells, so keep stackless collection off for pages.

### Document file input

For one explicitly selected file, send `SelectFile` with a document
key, a UTF-8 basename and one sealed attachment of at most 1 MiB.
An empty file still has an attachment. The browser owns the path
grant and the read. The renderer resolves the key to a stable node
ID. `lb_select_file` requires a connected file control in the open
document, copies the bytes and passes the selection to LibWeb.
The command acknowledges submission. Run the event loop for the
trusted input and change events.

The static request test moves the node before selection, checks
the resulting File and events and repeats after removal to require
rejection. Pair with Manganese's `uploads.py` for the real CDP
selection, host grants and a binary Fetch through the browser.

### Relayed HTTP documents

For top-level HTTP responses accepted through the appliance relay,
send `ToPage::SetRelayedAddress` with the sealed address and call
`lb_relayed_address` after installing the resource callback and before
opening the page. The URL must be canonical and omit credentials.
Keep the actual origin. The host's private alias must not acquire
loopback privileges merely because the relay listens on loopback.
The normal HTTP entry point retains its local address restrictions.

Run the static `requests --relayed-http` check. It verifies an insecure
context at the guest alias, a same-origin Fetch through the browser,
cross-origin refusal and rejection of malformed or misrouted addresses.
The browser remains responsible for enforcing the route.

### HTTPS documents

For a browser-accepted top-level HTTPS response, install the request
callback first and use `lb_https_address` before opening the page.
The facade takes a canonical HTTPS address without credentials and
sets the document and settings origins. The earlier `lb_address`
entry point continues to reject HTTPS. Only the browser validates
the network connection. Same-origin requests keep the document
scheme. No certificate or trust setting crosses this interface.

Run the static `requests --https` check. It verifies document
identity, secure context, a text POST and its response, cross-origin
rejection and refusal to replace the initial address. A script can
push or replace a same-origin document by path and query. Run
`requests --https-receipt` and `requests --https-refused` to check
a filtered referrer before the first script and refusal across ports.
The Manganese tests separately exercise certificate verification
and HTTP/2 uploads. HTTPS child creation remains open.

### Document HTTP POST

The static request adapter admits a same-origin HTTP or HTTPS Fetch or XHR
POST from a document. It has no navigation or worker entry point.
A pending request owns at most 1 MiB of upload data. After taking
the serial, call `lb_post_body` and copy the span before completing
or cancelling that request. The content tag distinguishes bytes
without a declared type, UTF-8 plain text, octets, JSON and UTF-8
URL-encoded form data. Other types fail the request.

On the page channel, answer `TakeRequest` with `Post` and one
sealed attachment, including for an empty body. Check the declared
size and the same strictly increasing serial as a GET. Only the
browser can resolve the reference, select the origin and attach
credentials. Cancellation follows the GET path. When the browser
accepts a same-origin redirect, it returns the status and a sealed
Location reference. Let Fetch apply the redirect mode, switch to
GET on 303 or replay the body on 307. Each hop consumes a new
request serial. Reject locations outside the document origin.
Run the static `requests` test and Manganese's `journey.py --case post`.

### Local blob downloads

LibWeb dispatches a hyperlink download through the page client.
The static client accepts HTTP and HTTPS top-level documents and looks up
the blob in the current agent's store. Both the initiating settings
and the blob's creating environment must match the live document.
A pending offer roots its blob until the synchronous copy, even if
the document revokes the URL after the click. Closing the page
drops the queue. It holds up to eight blobs and 16 MiB in total.

`lb_take_download` lends three spans to the caller. Copy them
inside the callback. Answer a `TakeRequest` turn with `Download`
and a sealed attachment, including a zero-length one for an empty
blob. The URL is at most 2,048 bytes and the suggested filename
is a UTF-8 basename of at most 255 bytes. The protocol rejects
leading dots, separators and controls. The browser checks the
origin and decides whether to publish. No filename grants the
page access to a path.

### Web Locks

A separate renderer has its own LibWeb lock table. In the static
embedding, append [the adapter](web-locks.rs) to LibWeb's lock table
and apply the matching Manganese binding patch. The lock manager
still creates the request, retains the callback and settles the
promise. The host selects the partition from the committed document.
Neither a renderer number nor the introspection label identifies
a client across processes.

[Lock commands](../../crates/web-protocol/src/storage.rs) use the
nested storage exchange. An acquisition carries a nonzero local
number, a name of at most 2,048 UTF-16 units and a client label of
at most 128 units. A successful reply admits the request to the
queue. A conditional miss invokes the callback with null. Each
grant or displacement arrives in a fresh turn as
`lb_web_lock_notice`. The browser removes all entries for a client
when it retires and all entries for a renderer on teardown.

A snapshot is a sequence of records. Each starts with four UTF-16
units giving the held and shared flags (zero or one), the name
length and the client label length. The two strings follow in
that order. Rejection or malformed snapshot data must reject the
promise. The static bridge keeps the original table when no host
service is installed.

### Local child documents

The static facade accepts the first replacement of a direct child's
initial blank document under an HTTP parent. [Local navigation](local-child.h)
checks the parent, initiator, active origin and sandbox flags. It passes
an inline `srcdoc` or a [host response](requests.md#child-html)
to LibWeb's navigation population and history executor. The queued
operations capture a traced client and value IDs. They look up the
target again and require the entry to match before applying it.
A `javascript:` URL runs inside LibWeb, which announces it without a
start request. Following one is not a refusal unless its script
produces a replacement document. `navigation --script-links` checks
both outcomes.
Unsupported navigations still prevent capture. Local frame content
never crosses an origin boundary.

[Replay](local-raster.cpp) paints same-origin local viewports before
their parent. The parent borrows the surfaces for one synchronous
display list replay using the in-process navigable IDs. One capture
admits up to 16 nonempty child surfaces, 8192 pixels per axis and
2,097,152 child pixels in total across the tree. A missing surface
or an unsupported context fails the capture. Keyboard input follows
LibWeb's focused navigable after checking that its document is still
local to the page origin. A click can therefore focus an input inside
a frame without changing the top-level evaluation context.

### Local frame inventory

Call `lb_local_frames` after a commit or a DOM change. It walks the
live direct local children in tree order. Its callback borrows the
name, falling back to the element ID for an unnamed frame. Copy the
name before returning. Returning false aborts the walk. Discard the
whole response on failure. Neither the callback nor the lookup of
[child fetches](requests.md#child-html) keeps a removed child alive.

The [page protocol](../../crates/web-protocol/src/frame_tree.rs)
limits a reply to 16 distinct keys and bounds each UTF-8 name so
all entries fit one packet. A key relates observations within one
parent commit. The browser assigns frame and loader identifiers.
A fetched document also carries the serial of its successful HTML
request. Record this serial by document ID only after the history
operation applies. A rejected replacement must leave the previous
document's serial intact. Look up its URL and identifiers in that
commit's host records. The page cannot supply another URL or security origin.
Initial blank and inline documents carry no serial. Remote children
and nested trees remain outside this query.

### Remote child documents

The [remote navigation adapter](remote.h) admits one direct child
between the two different HTTP loopback hostnames. It refuses a named
target, non-default referrer policy, sandbox flags, a fragment and a
second child. The parent uses LibWeb's remote navigable after unloading
the initial blank. Its display list never receives a child surface.

When dispatching a mouse or wheel event, supply writable storage for
one `lb_frame_point`. A return of 3 means that LibWeb hit the remote
navigable. The facade uses the same remote target and child-local
coordinates as the donor's [event loop](https://github.com/LadybirdBrowser/ladybird/blob/1f8ec02e2e85d75e49e53f60400306f667f28ce9/Libraries/LibWeb/HTML/EventLoop/EventLoop.cpp).
The parent reports only the point in this command's reply. The browser
checks it against the active child's viewport and forwards the original
action once. A child has no further target. The parent cannot send input
while the browser is polling for network or frame actions.

Initialize the parent normally and the child with `lb_initialize_frame`.
The latter starts with an opaque parent in LibWeb's remote graph.
Call `lb_frame_address` with the browser-validated destination and
the parent's serialized origin with a trailing slash. Only then open
the child's document. Both processes install `lb_install_frame_sink`
before opening. The open callback carries the parent's measured
content box. Check both axes and area, then set the child's viewport
before its parser runs. Keep that size over reload. Resizing a live
child is not supported yet. The browser issues `lb_frame_loaded` in the parent
after a successful child commit, including after a reload. Check
`lb_has_remote_frame` on each turn to retire a detached child.

LibWeb checks the sending realm and target origin. The sender passes
a record to the sink without buffers, transferables or side tables.
Parse [the restricted record](../../crates/web-protocol/src/frame.rs)
before forwarding and on receipt. Only call `lb_deliver_frame` with
the live peer's validated bytes. The receiver gets its source origin
and window proxy from the replicated graph. The browser must discard
the old process and pending deliveries when the document changes.

LibWeb defers a parent navigation to the host when the tree includes
a remote frame. The parent handles its local `beforeunload` and
rechecks that the navigation is still parked. Before acting on
the parent request or a child reload, the browser must send
`FrameEvent::BeforeUnload` to the active child. Its page thread calls
`lb_frame_beforeunload` and acknowledges success. Do not start a
request on failure. Only a tree with one direct remote child and no
other descendants can use this path. A document with sticky user
activation could need a prompt and remains unsupported.

Run `lifetime --frame-owner` and `lifetime --frame-root` in fresh
processes with the static build. The browser checks the two processes
together with `journey.py --case remote-frame` and the pool test.

### Remote child pixels

Only the browser receives both images. Give `lb_render_layer` the
current child viewport and a parent image buffer sized for the
requested viewport or whole document. The parent replays its display list
with an opaque black rectangle at the child draw, then white at
the same position. Both draws use the current clip and include
later occlusion. Skia can draw into a temporary surface, where
clearing the rectangle would expose the parent's background.

With source-over blending, the black pass gives premultiplied RGB.
Subtracting it from the white pass gives the child contribution.
Reject unequal channel differences, changed placement, fractional
positions, resampling and multiple placements. This does not cover
arbitrary filters or blend modes. An offscreen child needs only
the first pass.

For a visible placement return `FromPage::Layer` (wire tag 73)
with signed pixel offsets. The browser must pair it with an opaque
`FromPage::Frame` from the active child at the agreed size. Call
[`FrameLayer::compose`](../../crates/web-protocol/src/frame.rs)
on a private copy of the parent image. Discard it if validation
fails. The child never learns what covers it and the parent never
receives child pixels. Without an opening use the opaque frame path.

The `--frame-owner` check samples both edges of the opening and
rejects a short output buffer and stale child dimensions. Run the
Manganese `remote-paint` journey to compare the composite with the
same tile clipped and partly covered within a single document.

## Binary Wasm responses

The asynchronous GET completion takes a response format. Match the
browser's final MIME type before sending any bytes. Only an exact
`application/wasm` result, compared without regard to ASCII case,
selects `ResponseFormat::Wasm` (wire tag 46, `LB_RESPONSE_WASM`).
Ordinary text uses tag 17, `LB_RESPONSE_TEXT` and strict UTF-8.
The adapter supplies the matching Fetch content type. Neither path
changes who can issue a GET, the 16 MiB cap, attachment sealing,
status checks or the one completion per serial rule. Raw bytes have
no execution authority. The WebAssembly decoder and validator still
run inside the interpreter process.

The static `requests` test checks that an unrecognized format and
invalid text leave the serial available. It verifies the binary
round-trip and response MIME on a successful completion. The [wire tests](../../crates/web-protocol/src/tests.rs)
also reject wrong tags and lengths. This changes the C signature of
`lb_response`. Build all callers and the facade from matching sources.

### Canvas replay

The static host has no compositor process. Keep LibWeb's recorder and
LibCompositing's tape validation, drawing state and replay. The
[local transport](canvas-transport.rs) holds one CPU surface. Replay
each command synchronously, borrowing the fonts, images and other
canvas surfaces for that draw. A new painter restores the saved state.
A weak entry in the [page thread's table](canvas-surfaces.rs) lets
the document resolve a live canvas ID. Drop that entry before the
owning surface. Reject a missing surface when replaying the page.

The C++ pointer returned by `wrap_bitmap().leak_ref()` owns one
strong reference to the same Rust allocation. At the pin,
[PaintingSurface::into_ffi and retained_from_ffi](https://github.com/LadybirdBrowser/ladybird/blob/1f8ec02e2e85d75e49e53f60400306f667f28ce9/Services/Compositor/Rust/src/surfaces/painting_surface.rs)
use `Rc::into_raw` and `Rc::increment_strong_count` respectively.
Registration drops the temporary second reference. Only
`lb_canvas_release` spends the first via `unref()`. For snapshots,
[create_from_anon_fd](https://github.com/LadybirdBrowser/ladybird/blob/1f8ec02e2e85d75e49e53f60400306f667f28ce9/Libraries/LibCore/AnonymousBuffer.cpp)
adopts the descriptor before attempting the mapping.

Install all three callbacks with `lb_install_canvas_codecs` before setting the
page URL. A readback needs a new, zero-filled file that can neither
grow nor shrink and has the execution seal. It remains writable
inside this process. The [CPU painter](local-canvas.h) copies the
rectangle synchronously. Subsequent drawing cannot change an earlier
snapshot. Blank canvases use the same allocation. Limit each bitmap
to 8,192 pixels per side and 2,097,152 pixels total. Only sRGB is
supported. The JPEG and WebP callbacks borrow tightly packed
premultiplied BGRA. Each delivers one stream to the caller's sink.

Use Manganese's matching static overlay for the transport, registration
and encoders. The [static checks](https://github.com/laputa-systems/manganese/blob/e23c37fd/oracle/harness/engine-page/check-static.sh)
build `requests.c` with `LB_MANUAL_TICK` and run both overlapping
GET variants to check partial, duplicate and late installation.
The same runner links `lifetime.o` to exercise maximum dimensions,
pixel limits and allocation refusal. Run `journey.py --case canvas` for blank export,
readback, save and restore, clipping, a second canvas, offscreen
drawing, reset and page pixels. Run `--case jpeg` to compare the
exact bytes with Hydrogen across three sources and six quality
settings. Run `--case webp` to check display and export of a still image.
Do not infer GPU, video, worker or wide-gamut support.

### Same-document history

The static page replaces its blank entry with the loaded URL and
origin and gives the document that entry before startup scripts.
Without a latest entry LibWeb expects the document to be the initial
blank one on the first fragment navigation.

LibWeb changes the active entry and the script-visible history. For
that same navigable and document the page client records the step,
current entry and count, then completes the operation so the executor
can release its pending entry. A same-origin iframe
can replace its local entry at the parent's current step, both when
its initial blank document opens and for a later `replaceState`.
It cannot increment the joint count. The page resolves the target by navigable
ID and checks its live document ID, origin and latest entry. Child
pushes remain unsupported. No Hub is running. Traversal and a
new document still need a browser decision. Do not treat the current
page's pixels as a completed unsupported navigation.

For a [script-initiated document load](requests.md), the static host
can start a fresh renderer at another loopback origin. Use
`lb_address_with_referrer` in place of `lb_address` to set the browser's
filtered referrer before document-start scripts. HTTPS requests must
stay on the same origin and have the resource callback. A page with no
referrer keeps the original address call. Run the embedded `navigation`,
`origin-navigation` and `https` journeys.

The browser can also send `NavigateFragment` with a sealed URL.
Both sides check that only the fragment changes. The page refuses
credentials, noncanonical URLs and text directives, then calls
LibWeb's fragment navigation on the current document. It reports
`FragmentNavigated` only if LibWeb installed a new entry at that
URL. A handler can cancel even a repeated destination. The browser
keeps the loader and services any storage or cookie calls during
the operation.

Script and link fragment commits produce `FragmentChanged` records
before the next document request. They carry the full address and
push or replace mode. The browser checks the live document and base
URL before updating history. A commit notice cannot authorize a fetch.
Browser-initiated pushes already have their own synchronous reply.

For Back and Forward on that loader, `TraverseFragment` supplies
the signed entry offset and expected address. The page checks both
against the live Navigation API entries and document identity, then
uses LibWeb to fire the traversal event and apply the history step.
The static `navigation --scripts` test rejects a wrong address and
out-of-range offset, then traverses both ways, checking the original
entry, hash changes and absence of duplicate notifications. This
does not implement a joint history for child frames or the Hub's
script-initiated traversal queue.

Run static `navigation --blank-history` to check the initial entry
and automation flag, rejected base changes, repeated destinations
and a trailing empty fragment. Three pushes produce three new
entries and two hash changes. The origin stays opaque.
Run the static `navigation --scripts` check for the initial entry, a
fragment link, its one hashchange without a network request,
cancellation of a repeated fragment and a replace followed by a push. After a successful render, `history.back()`
must leave serialization and both pixel calls unavailable until the
host can implement traversal. The page starts with one history entry.
Compare length changes in browsers that start with a different count.
The check also appends a blank iframe after the push and replaces
its state. The parent's length, entry count and index must stay
unchanged. Opening and removing the child still leaves a renderable
page. After a traversal request, serialization, rendering and capture
must refuse to return the old page. The default `navigation` check
also tries a push from a child and requires serialization to refuse
the stale document.

### Reading the live document

For the static build, append `mod probe_snapshot;` to the donor's
`Libraries/LibWeb/Rust/src/dom/mod.rs`, place [snapshot.rs](snapshot.rs)
beside it as `probe_snapshot.rs` and apply [listener-count.patch](listener-count.patch)
at the source root before compiling LibWeb. The shared build still
uses [the C++ traversal](inspect-page.cpp). Both expose the same
[callbacks](probe.h). The static facade checks the page and passes
its active document to Rust. One entry token covers the traversal.
Names and values live through one callback. Listener counts include
the window. The heap and version queries still use C++.

Run `navigation --snapshot` and `lifetime` with the static page
libraries. The former checks all 13 records for ten connected nodes
and three attributes. It includes a lazily synchronized inline
style, a qualified SVG attribute, a comment and a lone surrogate
converted to the replacement character. It repeats the walk,
refuses each callback in turn and rejects a closed page. The latter
checks that both the parent and pending text keep their IDs through
young and full collections. Completing the request replaces the
text and preserves the parent. Both tests passed against the old
and new traversals.

### Accessibility inspection

After a DOM snapshot, call `lb_accessibility` to visit the current
document's computed accessibility tree. Each callback borrows the role,
name and description until it returns. Parent records precede children.
Match IDs to the snapshot inside the renderer. Nodes outside the light
DOM may lack a snapshot key. Returning false stops the walk with status 2.

### Keyboard and text input

The static trial accepts [one focused input](../../crates/web-protocol/src/input.rs)
at a time. The browser sends `ToPage::Keyboard` (45) without a
descriptor. Text carries up to 4096 UTF-8 bytes. Select-all down
and up carry only `a` with tags 5 and 6. Both use the Page key
handlers with Control so a canceled keydown leaves selection intact.
Backspace uses BS for down and up. Shifted letters use uppercase
ASCII with wire tags 7, 8 and 9 for raw down, character and up.
The facade takes the same uppercase byte with ordinary split phases.
Other keys carry an unmodified lowercase ASCII letter, digit, space or
Enter (CR). `KeyboardProcessed` (40) acknowledges dispatch with the
matching ID even if a listener prevented the edit. Unsupported input
cannot be truncated or treated as another key. The production pin
predates this command.

For a seat copy, `CopySelection` (156) requests the focused selection.
`SelectionText` (157) carries at most 4096 UTF-8 bytes. An empty
selection, including a password selection, leaves the clipboard alone.
Paste uses keyboard wire phase 10 and facade phase `LB_PASTE`. It takes
the normal paste path so the document can cancel insertion. Both
operations use the same focused, same-origin check as keyboard input.
The browser owns the clipboard and must authorize the seat gesture.
Update both ends before using these tags.

The [facade](probe.h) accepts at most 4096 UTF-16 code units.
This is a bound on the memory it may borrow. The browser and wire
separately limit UTF-8 bytes before conversion. Only an insertion
lends UTF-16, with a non-null pointer even for empty text. Key phases use a null pointer and length
zero. Validation precedes dispatch and request polling. Combined
keydown and keyup go through LibWeb's Page handlers. They supply
the default action and release held scroll keys. For split input,
[the adapter](keyboard.rs) sends raw keydown without inserting and
sends keypress on the character phase. If keypress moves focus it
skips insertion. The pinned Hydrogen browser instead restored focus
and inserted into the original field for the same two-input
fixture. That difference remains open. Text insertion fires
beforeinput and textInput,
then checks the active document and gets the current edit target
again. With no selected content, inserting an empty string skips
both event dispatch and editing. With a selection it replaces the
selected text and fires the trusted insertion events. This matches
frozen Hydrogen for a focused text input. Each path scopes script
edits to the user interaction.

[The fixture](navigation.c) requires `-DLB_MANUAL_TICK` and
`--keyboard`. It checks the closed-page and invalid argument paths,
trusted key order, Unicode, cancellation, empty replacement at a
caret and over a selection, focus changes and a synchronous script
edit. Manganese's private build uses this same
protocol revision. It also checks a released Space scroll on the
browser side. The adapter requires the donor's abort-on-panic profile.
The host cannot resume an interrupted event dispatch. It treats
renderer exit as failure. This fixture needs Manganese's page
link. Vanadium's workspace checks only exercise the wire.
The [static replay](https://github.com/laputa-systems/manganese/blob/2b2e97ee/oracle/harness/engine-page/check-static.sh)
runs the linked navigation test. The keyboard trial leaves modifiers, repeat, IME,
shortcuts and platform key bindings open.

### Desktop settings

Use the static page with the browser's navigator binding. The host
supplies the user agent, UTF-8 platform and preferred languages
through `lb_identity`. The navigator reads the platform synchronously.
The receiver copies the bytes before returning. The default is the
donor's platform until the first update. The static headless host
sets the page's WebDriver flag before running document scripts.
The request fixture checks `navigator.webdriver` independently of
the override values.

The browser sends a complete desktop viewport, locale and time zone
in [`Emulate`](../../crates/web-protocol/src/lib.rs). The page replies
with `Emulated` for the same request only after `lb_emulate` accepts
all fields. The viewport has the same pixel limit as capture. Each
name fits in 128 ASCII bytes. The protocol checks the spelling and
LibUnicode checks availability. Changing the time zone invalidates
LibJS's cached system zone. Updating the navigator's languages
reapplies the selected locale so Intl can differ from the navigator.
These defaults are process-wide. This relies on the static page's
single thread and one top-level document per process.

Run the [request fixture](requests.c) in the static replay. It checks
a pre-script viewport, subsequent sizing and JavaScript date offsets
in winter and summer, a non-ASCII platform and restoration of UTC.
A refused viewport, locale, zone or identity must preserve the prior
values. The fixture exercises the 2,097,152 pixel limit, rejects a
larger viewport and refuses emulation and identity after page close.

### Awaiting promises

Use the matching browser and [protocol](../../crates/web-protocol/src/lib.rs).
`AwaitValue` runs one classic script. Immediate results follow the
same rules as `lb_inspect`. A LibJS Promise gets a collector root
and a rejection handler mark, following LibWeb's WebDriver binding.
Keep the page's execution context active until the mark is set.
The rejection tracker needs a current realm even if the classic
script has already returned. The facade checks the state without invoking user code or reading a
`then` property. It releases the root on a terminal result. A pending
reply keeps the root under the original request ID. Source, callback
and output pointers are borrowed for one call only. The limit is
16 outstanding waits per page. A duplicate pending ID or an extra
wait at the limit fails before the script runs.

A new `PollEvaluation` reads one earlier result. It cannot run the
source again, pump the page or start a nested service exchange.
`CancelEvaluation` releases the root and leaves the JavaScript
operation alone. Polls and cancellations use fresh command IDs,
and every reply echoes its own command ID. The host must also
check the outstanding ID and page. The single page owns this
thread's VM. Closing it releases every remaining root before
heap destruction. Multithreaded or shared-heap use needs another
lifetime review.

The same primitive, object and array limits apply after fulfillment.
Only primitive rejection reasons cross the boundary. Rejected objects
and script exceptions produce a generic exception. To inspect
an object by reference, use a [retained result](#retained-results)
instead of waiting for its value.

Run [lifetime](lifetime.cpp) in the static browser replay. It keeps
a Promise across young and full collections, resolves a data object,
polls the final result once and rejects stale operations. It checks
immediate and microtask rejections, including an object reason, then
runs another script. It fills all slots, checks that a refused script
never sets its global, reuses a canceled slot and closes the page with
all slots occupied.
See [host turns](requests.md#waiting-for-a-script-result) for the
browser side.

For `CollectGarbage`, call `lb_collect_garbage` between script calls
on the open page's thread. It runs LibGC's full collection and
memory return. The fixture exercises this entry point before polling
a fulfilled Promise and checks that a closed page refuses it.

### Retained results

`ToPage::ResolveNode` adds a request to exhaustive protocol consumers.
The embedded page binds a current snapshot index directly to its main
realm wrapper with `lb_resolve_node`. The browser checks the session and
document before sending the index. The returned node shares the same
quota and release path as evaluated objects.

Use [the object commands](../../crates/web-protocol/src/handles.rs)
for one document. `lb_inspect_object` accepts a fresh request number
and a borrowed invocation. With `LB_RETAIN`, a primitive returns
immediately. An object gets a LibGC root under the request number.
Only its kind crosses back to the caller. Neither retaining it nor
releasing it reads its properties. The browser assigns the public
object ID, limits its use to the same session and releases the
entry when its group or session ends. Closing the document releases
the entire table before heap teardown.

An invocation borrows up to 64 arguments. The receiver can be the
global or a retained object. Arguments can be retained objects,
undefined or complete JSON values. The declaration and JSON share
one sealed 1 MiB UTF-16LE attachment. Parse the data in LibJS and
hold the argument list across collection. Only the declaration is
code. Choose a retained, copied or awaited result. The ordinary
copy limits still apply. There are at most 256 live roots for
inspected objects, separate from the 16 pending evaluations.

[The lifetime probe](lifetime.cpp) keeps a node and another object
across collection, checks receiver and argument identity, then
checks release and stale references.

### Dedicated worker

The static build also includes [a worker entry point](dedicated.cpp).
Use a fresh process. LibWeb's worker event loop owns its own task
queue and stopping a worker can interrupt its VM. Sharing the
document's VM would also interrupt the owner.

Call `lb_initialize_dedicated` once, reserve the parser work area
with trusted input and apply the page limits before supplying any
caller data. `lb_run_dedicated` takes the browser's canonical HTTP
address, a serialized window environment and name, sealed source
and the worker type. Wire tag 74 selects a dedicated module worker.
Keep a classic worker and a module worker distinct before parsing.
The browser has already fetched the entry. Supply it once to
LibWeb's module graph fetch at the exact entry URL. Route imported
scripts to the browser through the same-origin worker request path.
LibWeb owns linking, the module map and evaluation. Enable the
inside port after the graph loads and the entry runs. A graph
failure terminates startup and reports an error to the owner.

The global scope retains the inside port. Its
entangled relay stays rooted until process exit. `lb_step_dedicated`
drains ready tasks and reports closure or a delay to the next timer.
A delay of zero means the agent can wait for input.
Use `lb_inspect_dedicated` only after starting the script and before
the worker closes. It evaluates in that worker's realm and borrows
the same result sink as `lb_inspect`. The browser binds the inspector
session to that worker's lifetime.

The worker can start same-origin HTTP GETs during script evaluation,
a message or a timer. Call `lb_step_dedicated` before taking requests.
In this role `lb_take_request`, `lb_check_request`, `lb_response` and
`lb_network_error` take a null document. Use that form only between
successful startup and closure. The host owns the network,
cancellation and response budget. The worker has no document,
parser resources or rendering opportunities.

For [a service worker](service.cpp), install `lb_install_service`
on the document thread to handle a registration job. Initialize
a fresh process with `lb_initialize_service` and the same limits.
Pass the same module flag from the registration callback through
`lb_run_service`. The wire uses tag 62 for classic and 81 for module
service workers in both directions. Only a module registration can
request static dependencies. LibWeb uses the worker's module map and
checks for top-level await throughout the graph. A module must finish
evaluation synchronously with a fulfilled result before installation.
A missing import, wrong dependency type, link failure, asynchronous
module or thrown exception rejects registration with TypeError.

Poll `lb_take_service_state` as the agent runs.
The agent dispatches install and activate events, including promises
passed to `waitUntil`. Report installation and then activation to
the client with `lb_update_service`. An activation can claim the
client. If the entry lacks a JavaScript media type, report
`LB_SERVICE_BAD_TYPE` to reject the pending job with SecurityError.
For other startup and installation failures report `LB_SERVICE_FAILED`.
Discard the agent in both cases. A pending `ready` promise survives
for the next registration in the document.

Only an active agent can take a client message
with `lb_service_message`. Its callback borrows the realm, client
snapshot and origin for the call. A registration ends with its
client. This path omits persistence, update jobs and fetch events.

The [protocol](../../crates/web-protocol/src/worker.rs) uses tags
58 through 64. A fresh serial identifies an agent on the document's
channel. A separate command sequence controls the worker. The host
relays one structured clone per message, up to 4,096 bytes, without
attachments. The script source travels separately in a sealed file.
The host can relay one transferred port by keeping an endpoint in
each process. Neither channel accepts a serialized descriptor. The browser owns script
loading, scheduling, the deadline and both channel lifetimes. The
standalone page checks compile this entry point. Use Manganese's
static browser to run the two roles together.

### Viewport and interaction

The viewport call uses LibWeb's layout overflow and scroll offsets.
`lb_boxes` reads committed element boxes in a single layout pass and
maps each to an axis-aligned visual viewport rectangle. Elements without
committed boxes are omitted. This does not represent rotated corners.
It reserves a 15 CSS pixel gutter on either axis with overflow and
reflows to the resulting client size. The bitmap uses the outer size.
When there is no room for content, restore the last client size and
scroll offset before returning unsupported. The test rejects a 1×1
viewport at row 400, accepts a short wide one, rejects a narrow tall
one and checks that the original viewport can still be used. It also
checks the render buffer size and rejects a click outside the client.
On a live resize, keep the current client size while its gutters still
have overflow. If a gutter becomes unnecessary, try the outer dimensions
once before reserving gutters again. After removing tall content and
shrinking a scrolled 8,192 pixel block the test requires the full client
size, a zero horizontal offset and the original blank pixels.

[scroll.c](scroll.c) compares the selected element with the light DOM
snapshot and checks its bounds before and after scrolling. On a page
1,150 pixels tall, the same red box appears at document row 710 and
viewport row 310 after scrolling 400 pixels. The full captures must be
byte-identical. LibWeb delivers trusted click and wheel events. Without a
compositor the host applies uncanceled wheel motion to the viewport.
The test covers both directions, cancellation and clamping.

`lb_fragments` reads element client rectangles or the rectangles of
a DOM range over a text node. [The Rust glue](navigation.rs) takes a
copy before calling the host, in source order and relative to the
viewport. An element without boxes emits no rectangles. A missing
node, a refused callback and an empty result are distinct outcomes.
The host must discard partial results on refusal. These rectangles
cannot represent rotated quads. Nested scrolling and fractional
viewport motion remain open.

Manganese's static `geometry` journey uses the same backend node
IDs before and after scrolling 40 pixels and hiding the element.
The element and its text child each returned four fragments matching
the page's own element and range queries, then none. An overflowing
1 by 1 capture failed as expected and restoring 800 by 600 returned
the original PNG. The companion `services` and `startup` journeys
cover storage and cookies on deferred turns, script order, immediate
execution and removal. See [the browser checks](https://github.com/laputa-systems/manganese/tree/main/oracle/harness/engine-page#static-browser).

The confined Manganese test then used one live document for the click,
[request lifecycle](requests.md) and five sealed frames. The first
local recording attempt started a thread before the filter. Its repeated
futex failures ceased with synchronous recording. The shared build still starts
threads. The static [browser guard](https://github.com/laputa-systems/manganese/blob/003c42c6/oracle/harness/engine-page/charged.rs)
checks for a single page thread before confinement. Neither path qualifies general rendering or synchronization
under the production address limit.
