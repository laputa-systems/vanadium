# Host turns for a real XMLHttpRequest

Run the opt-in trusted fixture on Threadripper with the system allocator
build of Ladybird 1f8ec02. Use the prerequisites in [README](README.md).
Set `LADYBIRD` to the absolute donor checkout path.

```sh
export TMPDIR="$PWD/.work/tmp" LADYBIRD
agent-admit --memory-max 2G --wait 30m -- cpu-slot run --cpus 2 -- sh -ec '
    tools/libweb-probe/build.sh "$LADYBIRD" --requests
    cd "$TMPDIR/libweb-probe"
    ulimit -c 0
    ulimit -t 10
    timeout -k 2 15s unshare -Urn ./smoke
    timeout -k 2 15s unshare -Urn ./requests
    timeout -k 2 15s unshare -Urn strace -f -s 96 -o requests.trace ./requests
    timeout -k 2 15s unshare -Urn strace -k -e trace=getrandom,writev -o random.trace ./requests
'
```

The ordinary library and smoke test retain about:blank. The separate
`libweb-probe-requests.so` supports the calls in [probe.h](probe.h) for
one page per fresh process. Use only the trusted [in-memory fixture](requests.c)
or the Manganese page trial. The browser owns authorization, network,
storage and execution limits. The fixture itself provides no confinement.

## How the request crosses the boundary

1. `lb_initialize` uses the window agent setup from Ladybird's WebContent.
   The test window helper leaves a realm on the execution stack, which
   aborts the first event loop microtask checkpoint at
   `Bindings/Rust/src/html/microtask_queue.rs:367`. The opt-in build
   installs the event loop plugin and initializes the agent directly. It
   assigns the document and settings the fixed URL and origin for
   `http://127.0.0.1:8000/`. This exercises a fixture, without navigation.
2. After `lb_open`, script starts asynchronous XHR in `lb_eval`.
   The inline executor forwards commands to the pinned FetchEngine,
   replacing its network loader on StartFetch. It assigns the nonzero
   process-local FetchId when a redirect chain has no ID yet. The pinned
   engine never reuses a FetchId in a process. Only the in-process loader
   sees these IDs. There is no redirect service. The loader retains
   the engine's response callbacks. It accepts one outstanding bodyless
   GET to the exact fixture URL ending in `/next`. Other loads reaching
   it receive a network error.
3. `lb_take_request` copies the resolved path and supplies a nonzero
   serial. `lb_check_request` reports whether it remains active. The host
   supplies exactly one `lb_response` or `lb_network_error` for that serial.
   The loader discards a late answer after abort. A successful HTTP
   answer passes headers, a whole body (even if empty) and completion
   to Fetch. The response has UTF-8 plain text and disables caching.
4. Host calls advance queued Core events and HTML tasks directly for
   up to 32 turns per batch. Draining Core events alone left the XHR
   at ready state 1 after delivery. Explicit HTML turns run the load
   handler and the queued microtask. Completion can run one batch before
   delivery and another after it. Take can advance further turns. There
   is no driver for timers, notifiers or arbitrary sockets. The outer
   process limits bound execution of individual script callbacks.

The test observes `start:1` while waiting and `200:live π:4:200`
after response. This checks the live DOM, ready state and the microtask
scheduled by onload. It also verifies serialization, insufficient output
space, malformed and duplicate replies, network error, abort, a denied
path and an empty 404 response.

## Resources observed

The original path at `7100a35` polled the event loop pipe and read 24
random bytes for each of five requests. Using host turns and the
process-local FetchId removes the poll and the eight-byte redirect ID
read in `LibFetch/Fetch/Fetching/Fetching.cpp`. The stock LibWeb still
calls `URL::Origin::create_opaque` in `snapshot_client_context` before
immediately overwriting that site with the document's site for cookies.

Manganese's isolated `oracle/harness/engine-page/replay.sh --requests`
variant constructs an opaque site only in the fallback branch. The
document and worker branches keep their original values. With that
variant the page filter admitted the live exchange, abort, network
error and Stop on a 384 MiB no-swap trial leaf. This test supplies the
reply from the protocol driver. It does not exercise a real server.
