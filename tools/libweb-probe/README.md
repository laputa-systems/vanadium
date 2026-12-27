# LibWeb interoperability probe

This standalone experiment tests a C caller against a prebuilt Ladybird
[1f8ec02](https://github.com/LadybirdBrowser/ladybird/tree/1f8ec02e2e85d75e49e53f60400306f667f28ce9)
musl checkout. No product build uses it. Run only the trusted in-memory
fixtures in `smoke.c`. The probe provides no sandbox, network service or
file service for documents.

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
fonts, and creates an empty 800 by 600 page. Each HTML or script input is
limited to 1 MiB of UTF-8. The document and traversable are GC roots through
close. The smoke test expects width 27, then `true:live:43` and serialized
HTML with the doctype and changed text. It checks invalid input, a
non-string completion, a short buffer and use after close.

Closing destroys the traversable and releases both roots. The window agent
lives until process exit. Ladybird's `shut_down_agent` rejects window agents.
The event loop is not pumped. This test does not cover navigation, async
completion, cancellation or raster output. Element snapshots need a compositor
host absent from TestPageClient. Fontconfig can report a missing default
configuration even when the bundled fonts load successfully.

The standalone smoke trace showed host file opens including fonts and cgroup
metadata, two memfds, one thread clone, and executable file mappings. No
anonymous executable mapping, executable mprotect or connect was observed.
This does not establish that page operations fit a confined host.

The page setup follows Ladybird's `Tests/LibWeb/TestInlineStyle.cpp` and
includes its `TestPageClient.h` directly. See [the upstream license](LICENSE.ladybird).
