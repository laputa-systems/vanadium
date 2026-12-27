# Host turns for a real XMLHttpRequest

Run the opt-in trusted fixture on Threadripper with the system allocator
build of Ladybird 1f8ec02. Use the prerequisites in [README](README.md).
Set `LADYBIRD` to the absolute donor checkout path.

```sh
export TMPDIR="$PWD/.work/tmp" LADYBIRD
agent-admit --memory-max 2G --wait 30m -- cpu-slot run --cpus 2 -- sh -ec '
    tools/libweb-probe/requests.sh "$LADYBIRD"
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
one page per fresh process. Only run the in-memory fixture in
[requests.c](requests.c). The experiment neither implements browser
policy nor confines untrusted script. Manganese would own authorization,
network, storage and the outer time and memory limits.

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
   replacing only the network loader on StartFetch. The loader retains
   the engine's response callbacks. It accepts one outstanding bodyless
   GET to the exact fixture URL ending in `/next`. Other loads reaching
   it receive a network error.
3. `lb_take_request` copies the resolved path and supplies a nonzero
   serial. `lb_check_request` reports whether it remains active. The host
   supplies exactly one `lb_response` or `lb_network_error` for that serial.
   The loader discards a late answer after abort. A successful HTTP
   answer passes headers, a whole body (even if empty) and completion
   to Fetch. The response has UTF-8 plain text and disables caching.
4. Host calls advance queued work with up to 32 nonblocking platform
   pumps per batch. Completion can run a batch before and after delivery.
   Take can advance further turns. There is no idle timer driver. The
   outer process limits bound execution of individual script callbacks.

The test observes `start:1` while waiting and `200:live π:4:200`
after response. This checks the live DOM, ready state and the microtask
scheduled by onload. It also verifies serialization, insufficient output
space, malformed and duplicate replies, network error, abort, a denied
path and an empty 404 response.

## Resources observed

In the five-request trace both thread starts occurred before the
`initialized` marker. Bootstrap includes an initial turn to start the
user agent style index. The main thread subsequently used nonblocking
`ppoll` on the event loop pipe, memory and synchronization calls, and ten
`getrandom` calls. The trace contained no sockets and no post-marker
file opens. The C fixture uses stdout for observations.

The stack trace shows two entropy reads per request. In
`Libraries/LibWeb/Fetch/Fetching/ClientContextSnapshots.cpp`,
`snapshot_client_context` constructs an opaque cookie origin (16 bytes)
before replacing it with the document's value. In
`Libraries/LibFetch/Fetch/Fetching/Fetching.cpp`,
`http_network_or_cache_fetch` chooses the redirect chain ID (8 bytes).
These calls recur after initialization. A host filter denying them or
event loop polling still needs separate integration work. These runs
used isolated network namespaces and left the production filter unchanged.
