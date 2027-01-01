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
    timeout -k 2 15s unshare -Urn ./requests --overlap
    timeout -k 2 15s unshare -Urn ./requests --localhost
    timeout -k 2 15s unshare -Urn strace -f -s 96 -o requests.trace ./requests
    timeout -k 2 15s unshare -Urn strace -k -e trace=getrandom,writev -o random.trace ./requests
'
```

Each build links its own smoke test. All variants start at
`about:blank` until given an address. Build without flags to check the
ordinary facade. `--requests` builds only the separate
`libweb-probe-requests.so`. It supports the calls in [probe.h](probe.h) for
one page per fresh process. Use only the trusted [in-memory fixture](requests.c)
or the Manganese page trial. The browser owns authorization, network,
storage and execution limits. The fixture itself provides no confinement.

## How the request crosses the boundary

1. `lb_initialize` uses the window agent setup from Ladybird's WebContent.
   The test window helper leaves a realm on the execution stack, which
   aborts the first event loop microtask checkpoint at
   `Bindings/Rust/src/html/microtask_queue.rs:367`. The opt-in build
   installs the event loop plugin and initializes the agent directly.
   Before `lb_open`, `lb_identity` installs the browser's user agent,
   platform and language preferences. The shared build requires the
   native platform. The [static page](README.md#desktop-settings)
   accepts live changes between turns.
   `lb_address` accepts `about:blank` with an optional fragment,
   a fresh opaque data document
   beginning with `data:text/html,` or a canonical credential-free
   HTTP URL on exactly `127.0.0.1` or `localhost`. The latter lets a
   named host exercise public suffix lookup in an isolated loopback
   test. Neither spelling grants access to the other. No renderer
   resolves names or opens sockets. The host owns that work.
   The facade updates the document and environment
   settings together. The fixture checks both `document.URL` and
   `location.origin`. `lb_title` reads subsequent title edits.
   Use [fragment navigation](README.md#same-document-history)
   for an existing document. This does not grant a new origin or
   permit a fetch to a different address.
   The static page also accepts a top-level GET from the current
   document under the default referrer policy. A click or a GET
   form can offer a same-origin path. LibWeb builds the query from
   successful controls and the submitter. A body, URL credentials
   and fragments stay outside this path. On `TakeRequest`, use
   `lb_take_navigation` to copy the latest still-parked request once.
   A short buffer preserves it. Check before taking a transfer and
   again on idle because a take can run timers. Return `Navigate` for
   a path with optional query. Only `NavigateUrl` may propose an
   absolute destination on the other port or host. The page supplies
   no source identity, target ID, request headers or method. The
   browser must check both hosts, the committed document, the target
   lifetime and each redirect before loading into a fresh renderer.
   LibWeb can defer the unload decision to the UI after input. In
   that case accept an activated page only if it is a single active
   top-level document with no beforeunload listener. Leave frame
   trees and prompts to the browser. Exercise this boundary with
   `requests --activated`. A navigation offer carries no grant of
   user activation to the browser or the new document.
   HTTPS allows only a same-origin path and query. Keep the origin
   and port through the handoff. Send the filtered referrer in
   `SetAddressWithReferrer`. The new renderer calls
   `lb_address_with_referrer` before scripts. The overlap checks cover
   replacement, supersession, a push and a refused origin. Reject
   repeated path separators at both ends of the wire. They remain
   valid in a query. The [browser journey](https://github.com/laputa-systems/manganese/tree/026ebed7cfc5fd6d4ec0455b8010ffc4654c887b/oracle/harness/engine-page#page-initiated-document-navigation)
   checks both history modes, an off-origin redirect, cancellation
   and continued operation of the original document while loading.
2. The page can start asynchronous XHR from script.
   The inline executor forwards commands to the pinned FetchEngine,
   replacing its network loader on StartFetch. It assigns the nonzero
   process-local FetchId when a redirect chain has no ID yet. The pinned
   engine never reuses a FetchId in a process. Only the in-process loader
   sees these IDs. There is no redirect service. The loader retains
   the engine's response callbacks. Only bodyless same-origin GETs on
   the configured loopback origin are eligible. Without browser services,
   the standalone fixture accepts one outstanding GET to `/next` without
   a query or to `/stock` with a query starting with `item=` and at most
   64 bytes long. With `lb_install_resources`, XHR and Fetch can
   submit up to eight requests. At most four are in flight, matching
   the browser limit. Waiting requests retain their callbacks and
   bounded paths. Reject URL credentials,
   repeated path separators and references exceeding 4096 bytes.
3. `lb_take_request` copies the resolved path and supplies a nonzero
   serial and request kind. Fetch, styles and scripts share one queue.
   During initial parsing the synchronous resource callback still
   supplies CSS and JS. Once `lb_open` returns, the browser must
   validate media type, successful status and UTF-8 for a stylesheet
   or script and refuse redirects before delivery. The page retains
   the kind with the serial, rejects non-text or partial replies and
   delivers the corresponding CSS or JavaScript content type.
   Offer the oldest waiting request first. An abort removes
   an untaken request immediately. With four serials still held by
   the browser, take returns zero until a completion frees a slot.
   `lb_check_request` reports whether a taken request is active. The host
   supplies exactly one `lb_response` or `lb_network_error` for that serial.
   The loader discards a late answer after abort. A successful HTTP
   answer passes headers, a whole body (even if empty) and completion
   to Fetch. Text uses strict UTF-8. The static browser can also
   return [binary Wasm](README.md#binary-wasm-responses). Both
   formats disable caching.
4. Take and live completions advance queued Core events and HTML tasks for
   up to 32 turns per batch outside initial loading. Draining Core
   events alone left the XHR
   at ready state 1 after delivery. Explicit HTML turns run the load
   handler and the queued microtask. In the static build a take can run
   abort handlers. Check all taken serials after the last take and
   before polling any transfer. Checking state and consuming aborted
   serials dispatch no queued work, so a check cannot invalidate an
   earlier one. The shared build also pumps on checks and before
   delivery. There is no driver for timers or arbitrary sockets in this
   shared library. The [static facade](README.md#static-page-experiment)
   supports timers and requested frames. The outer
   process limits bound execution of individual script callbacks.

The test observes `start:1` while waiting and `200:live π:4:200`
after response. This checks the live DOM, ready state and the microtask
scheduled by onload. It also verifies serialization, insufficient output
space, malformed and duplicate replies, network error, abort, a denied
path and an empty 404 response.

## Concurrent transfers

The [Fetch upgrade step](https://fetch.spec.whatwg.org/#concept-main-fetch)
consults the HSTS provider for a domain. At the pin, [a missing
RequestServer client](https://github.com/LadybirdBrowser/ladybird/blob/1f8ec02e2e85d75e49e53f60400306f667f28ce9/Libraries/LibWeb/Loader/ResourceLoader.cpp#L303-L310)
answers a pending lookup with true. Before the fixture provider,
five relative requests to `http://localhost:8000` reached the adapter
with scheme `https`. All failed its same-origin check. The
[fixture provider](requests.cpp) keeps any known answer, including
preloads. Only the explicitly configured HTTP `localhost` origin
has an empty dynamic store here. It runs in a fresh HTTP-only test
with no TLS history. Other lookups still use the original provider.
A general browser must use browser-owned HSTS state for network
decisions. This fixture does not supply that state.

With the static page inputs, run `lifetime --hsts` in the same
environment as `lifetime`. The [test](lifetime.cpp) calls the actual
fixture provider with a source that returns true, false or unknown.
A positive preload must survive for both the configured name and
another name. An unknown result stays unknown before configuration,
for another name and after teardown. Only the configured, active
localhost fixture turns it into a negative answer.

The `--localhost` test repeats the overlap checks with a named
origin. It also rejects a different port on the same host and an
IP address on the same port. The `--overlap` test fills eight slots,
takes four requests, rejects the ninth and aborts two waiting
requests and one active one. Both remaining queued requests must
start in order before a new request from the load handler. The
test delivers replies out of order and checks a replacement
during abort at capacity, a replacement during load, a path with
a query on either side of the 4096-byte limit and a network error
after abort. Only the first completion consumes the aborted serial.
The load handler can start a new request immediately. The adapter
removes the completed request before invoking callbacks. A taken
request still occupies its slot after abort until the host consumes
its serial. Late replies cannot change another transfer. The lifetime
test collects with three taken requests and one still queued, then
closes with one in each state. The shared fixture and the static
facade both passed the first overlap test. Run the extended checks
with Manganese's [static runner](https://github.com/laputa-systems/manganese/blob/e1c8ea78/oracle/harness/engine-page/check-static.sh).

## Waiting for a script result

For an [awaited evaluation](README.md#awaiting-promises), retain
the inspector command in the browser when the page reports
`EvaluationPending`. Return to the ordinary request and timer loop.
A Promise may depend on a transfer, later input, another evaluation
or a timer. Check the result after those turns and send it to the
originating session and command. A pending poll alone must never
schedule another poll. When an attachment disappears, cancel its
waits. On document replacement, reject pending commands and discard
their IDs with the old page. The new document has a new ID space.

## Styles and scripts in the combined fixture

The optional `lb_install_resources` callback lets the browser answer
a style or script request while the parser is waiting. The loader
requires a GET with no body or URL credentials. It rejects paths
starting with `//`. For a same-origin request the host receives the
destination and up to 4,096 bytes of serialized path and optional query. Web styles
and scripts keep repeated parameters and escapes. Extension package
paths still reject queries. A successful callback supplies one
UTF-8 body of at most 16 MiB and returns its nonzero resource serial.
Return zero on failure. Build both sides with this `uint32_t` return
type whenever calling `lb_install_resources`. The fixture sets the destination's MIME
type and status 200. It has no redirect or streaming support.

A static host must register a separate `lb_install_recorded_assets`
callback after installing resources and before setting the page address.
Without this opt-in all cross-origin styles and scripts remain blocked.
For HTTPS documents only this callback receives anonymous CORS style
and script requests as `LB_CORS_STYLE` and `LB_CORS_SCRIPT`. These
destinations carry a full cross-origin HTTPS URL of at most 4,096 bytes,
with no fragment or nondefault port. The loader rejects credentials,
Cookie and Authorization headers, worker requests and later requests
on this path. Returning success attests that an intercepted response
has status 200, the matching MIME type, one wildcard
`Access-Control-Allow-Origin` and no redirect. The host must refuse
unverified responses. The loader supplies the wildcard to Fetch
and marks the response `no-store`. The `requests --https` fixture
checks the computed style and script effect and requires that the
credentialed, no-CORS and alternate-port requests never reach the sink.

[Navigation](navigation.c) loads a stylesheet followed by an external
classic script. The script observes the styled element's 31 pixel width
and the next inline script reads that result. Under Manganese's page
filter, the first stylesheet tried to create a thread. Its test patch
runs the work on the page thread and delivers the result through the
existing deferred callback. The ten-tab Shadowdriver test exercises
both resources through the browser's network service.

## TrueType fonts

The static page can request a same-origin HTTP(S) font through
`LB_FONT` (wire destination 5). The host must check the path and
optional query against the committing document, reject redirects and
return only bounded `font/ttf` bytes. The loader passes binary data
to the font decoder. Workers and extension assets cannot use this path.

## Child HTML

The static host may answer `LB_CHILD_DOCUMENT` through the same
callback while the page is committing. Wire destination 4 requires
a matching commit ID and serial. Its attachment is bounded by
`MAX_HTML` (1 MiB). The host checks the destination before returning
HTML. The loader accepts only same-origin HTTP without credentials
or a fragment. For a GET it hands the browser the serialized path
and optional query, at most 4,096 bytes together. Keep the query
intact through the network request and in the child's document URL.
The reply still carries only a path. Check it against the path part
of the request and forbid redirects before accepting any body.
A direct `srcdoc` uses the same byte limit without contacting the host.
On a fetched child, keep the returned serial beside the navigable ID
for [frame queries](README.md#local-frame-inventory). The browser
checks that it belongs to a successful child load before reporting
the frame's URL, frame ID and loader ID to the debugger.

Run the static `navigation --child-form` check in a fresh process.
It submits a form to a named frame with automatic right-to-left
direction and repeated fields. Both the callback and the new
document must see the encoded UTF-8 query in order. A 4,096-byte
reference must load. Another byte must prevent the callback and
leave serialization incomplete.

Only while opening the document does a successful synchronous
resource fetch restart the 32-turn drain. Otherwise a run of
parser-blocking scripts can leave an accepted child in its initial
blank state. The host bounds fetches per commit. Tasks that make no
progress fetching resources cannot extend this allowance.

## Resources observed

The original path at `7100a35` polled the event loop pipe and read 24
random bytes for each of five requests. Using host turns and the
process-local FetchId removed the poll and the eight-byte redirect ID
read in the fixture trace in `LibFetch/Fetch/Fetching/Fetching.cpp`. The stock LibWeb still
calls `URL::Origin::create_opaque` in `snapshot_client_context` before
immediately overwriting that site with the document's site for cookies.

Manganese's isolated `oracle/harness/engine-page/replay.sh --requests`
variant constructs an opaque site only in the fallback branch. The
document and worker branches keep their original values. With that
variant the page filter admitted the live exchange, abort, network
error and Stop on a 384 MiB no-swap trial leaf. This test supplies the
reply from the protocol driver. It does not exercise a real server.
