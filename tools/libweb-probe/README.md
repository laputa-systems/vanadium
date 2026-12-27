# LibWeb interoperability probe

This standalone experiment tests a C caller against a prebuilt Ladybird
[1f8ec02](https://github.com/LadybirdBrowser/ladybird/tree/1f8ec02e2e85d75e49e53f60400306f667f28ce9)
musl checkout. No product build uses it. Run only the trusted in-memory
fixtures in `smoke.c`, `pixels.c` and `requests.c`. The probe provides
no sandbox, network service or file service for documents. The
[optional request experiment](requests.md) uses a fixed loopback origin
and a host callback to deliver an asynchronous response to Fetch.
Its event loop, origin setup and resource requirements differ from
the default probe below.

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

The smallest change to test in a donor fork is a sibling entry point
in `rasterize.rs` taking the document host, read scope and a borrowed
`FfiRasterPainter`. Reuse the existing arena read to clone the recording
and its tree. Keep both inside Rust. Pass `recording.display_list()` and
the tree to `DisplayListStorage::recorded`, then use `replay_display_list`
with the recording's root group color and a `ReplayCanvas` over the
painter. LibCompositing already implements `ReplayPainter` for that ABI.
The caller can supply `SkiaPainter::raster_painter()` over a local CPU
surface. The first experiment should reject any frame needing external
resources until the painter can resolve them. It must finish playback
before returning and propagate failures to the caller. This interface
has not been tested. The existing `--pixels` path still requires IPC and
compositor threads.
