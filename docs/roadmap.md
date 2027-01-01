# Roadmap

## Status

**2026-12-27. H3 met the build limits.** The owner accepted the [architecture contract](architecture.md). Numbers, the regexp engine, heap, parser, runtime and core have landed. All twelve pilot units appear in `make next`. [E1](#engine-selection) selected the embedded Ladybird engine for integration. Keep this repository's working engine as the control. The 12 builtin units stay parked even when `make next` lists them.

**Optional host access.** The [extension bridge](../tools/libweb-probe/README.md)
carries a single HTTPS pattern to the browser for a permission check,
request or removal. Rebuild the two peers together. Check denial, grant
and removal with an installed package and verify that worker calls
cannot prompt or acquire temporary tab access.

**Real-time Web Audio.** The [page mixer](../tools/libweb-probe/README.md#live-web-audio)
can return one stereo block with its next wake deadline. The host
chooses whether to play it. Rebuild both sides before enabling
the trial. Check suspend, resume, completion and close in both
window modes, then check the samples on the guest sound device.

**Clipboard requests.** The [isolated world](../tools/libweb-probe/README.md)
can request one plain text copy on its own reply channel.
Require a browser check of the extension, the active document and
user consent. Exercise the installed transcript workflow and verify
the bytes with a separate Wayland client.

**Worker notifications.** The [worker facade](../tools/libweb-probe/README.md)
and page protocol now carry a bounded basic notification to the
browser. Only the browser may match the package icon and permission,
assign an ID and present the message. Qualify the installed
transcript worker in the Manganese window and headless mode.

**Installed worker functions.** Allow up to 8,192 UTF-8 bytes for
an isolated function and its arguments inside the existing packet.
The [facade](../tools/libweb-probe/README.md) now requires an explicit
output capacity. Rebuild both sides of that call together. The host
still owns the tab and the permission check. Manganese
[read the transcript](https://github.com/laputa-systems/manganese/commit/6c2ff987e46982f30674e91db4c45fafa4fe7f8c)
through the installed package on both static runtimes.

**Extension worker responses.** The static page facade can now
preserve the JSON MIME type and UTF-8 text for the worker. Exercise
`navigation --extension-worker` for invalid input and parsing.
An HTTPS JSON reply to that extension can now satisfy Fetch credentials
mode `include` without sending cookies. Keep the host's GET
credential-free. The [local read](../tools/libweb-probe/README.md) for a worker GET
with a caller-supplied Authorization header now uses its own request
type. Do not forward the header or let a local read reach the network.
The [installed Organizer](https://github.com/laputa-systems/manganese/commit/2ff9dd98eefec94cfd538fed414b5dfebd696bf7)
read three synthetic chats and opened a filtered preview in Tinyland
and headless builds on both static runtimes. A listener verified that
the browser kept the read local.
Manganese [exercised the installed thread archive](https://github.com/laputa-systems/manganese/commit/3258b5aa729ae8bf57a0e8dcf90c037e57b08b36)
with the pinned worker, local replies and a real download.

**Local images.** [Manganese's WebP check](https://github.com/laputa-systems/manganese/commit/8faa09be888bdff7e47d5c1409a89e50d66d7593)
matched Hydrogen r2 for still image display and an exact RGBA
round trip through canvas and OffscreenCanvas. The direct donor
displayed the image but returned PNG on WebP export.
The [page facade](../tools/libweb-probe/README.md)
restores the JPEG, PNG or WebP content type from the image signature.
Keep the existing synchronous, borrowed decoder input and sealed
pixel file. Register the readback allocator and both canvas encoders
together. Qualify WebP pixels, export and refusal with the matching
Manganese overlay.

**Appliance HTTP.** The [embedded facade](../tools/libweb-probe/README.md#relayed-http-documents)
now accepts a distinct browser message for top-level HTTP responses
fetched through the guest relay. Preserve the original origin and
qualify it against bctl's host destination policy in Manganese.

**H5 measurements on the C1 candidate.** The [page-linked static
LibJS interpreter](https://github.com/laputa-systems/manganese/tree/97e92db3/oracle/harness/engine-js)
passed all 93,004 admitted test262 cases twice with grader `38344ee`
and once with `482fb08`. Adding text modules and following the
published ECMAScript 2026 and V8 bounds checks for DataView closed
the 21 gaps below. The protected control ledger is unchanged.

The [V8 script grader](shell.md#v8-scripts) at `482fb08` inventoried
9,701 files at the existing pin. On the same interpreter 587 passed,
37 failed assertions, `fuzz-accessors.js` threw TypeError and three
timed out. The remaining 9,073 files are deferred with reasons.
With [`printErr`](https://github.com/laputa-systems/manganese/commit/8128f8d1)
the static shell passed 588 of 628 at the same deadline, leaving 37
failures and three timeouts. Keep all 9,701 scripts in the report.
For example, `duplicate-parameters.js` checks diagnostic wording
and `this.js` expects a global object tag. Check the differences in
proxy enumeration, numeric results and prototype behavior separately.
The timeouts involve arrays or proxies with lengths of four billion
(`array-concat.js`), 2³² − 1 (`array-join.js`) and 10⁴⁰
(`es6/proxies-json.js`). Minimize those before widening the selection
or changing a limit.

**H5 on x86-64.** [Crabc and musl](shell.md#comparing-musl-and-crabc)
both retained all 28,349 control passes with 64,655 unsupported
cases. The first musl run timed out in both modes of
`staging/sm/expressions/nullish-coalescing.js`. An isolated retry
at the original limit reported unsupported eval and the repeated
full run matched the Crabc report byte for byte. The separate
[page-linked LibJS shell](https://github.com/laputa-systems/manganese/tree/7556792d94bdf33211f3a41d7b9b0368a0eacfff/oracle/harness/engine-js#crabc-on-x86-64)
passed all 93,004 cases on both C libraries. Manganese now has a
[full Crabc replay](https://github.com/laputa-systems/manganese/commit/b3bd2ce0eca4eb3dde8faf94800bd57694efad12)
alongside its musl control. At Vanadium `32ed6310` both builds
passed 54 browser journeys and 178 protected contracts. Each scored
19/23 on the managed Shadowdriver suite. Keep repeating the pair as
the host changes. Qualification of the final heap, host and shipping
binary remains open.

**H6 diagnostic.** The [Intl grader](shell.md#internationalization)
at `41c2a01` accounts for all 3,365 files held for Intl. On the
page-linked static shell from Manganese `cbd50a47`, 3,309 scripts
passed in both modes (6,618 cases). It still exits 1 with 14 files
marked failing and 42 skipped by the V8 rules. Running this alongside
the other graders reproduced all 93,004 language passes and the
same V8 script report. These results do not cover the browser's
locale data or close the en-US comparison.

Grader `25c8b52` now requires both the failing and the successful
V8 assertion controls. Before this change, a shell rejecting both
could receive credit. The faulty shell now earns none. On [the typed
module build](https://github.com/laputa-systems/manganese/tree/cbd50a47/oracle/harness/engine-js)
the complete V8 report matched the first run byte for byte. SIGINT
and SIGTERM tests checked child reaping and temporary file cleanup.

The [LibJS comparison](https://github.com/laputa-systems/manganese/tree/f905bad6/oracle/harness/engine-js) passed 92983 cases twice in this grader with the same IDs and no lost control pass. The [LibWeb experiment](../tools/libweb-probe/README.md) at `b8f0bc2` matched all 19 local pages and passed the unchanged ten-tab Shadowdriver crawler twice through Manganese. The browser retained network and storage authority. With single-thread collection the confined renderer survived a 24 MiB typed array. Exhausting one renderer's 64 MiB trial budget left its siblings running.

**P2 unpacked extensions.** The [page facade](../tools/libweb-probe/README.md)
supports installed pages, isolated scripts, one module worker per
active package, browser-mediated local settings and targeted
script calls. A script in the package's isolated world can return
a Promise. Use `navigation --extension-route` and the paired
`extension-scripting` journey for settlement and cancellation.
A top-level sender can have a browser tab number.
A popup has none. Named ports carry connect, post and disconnect
events with distinct tags. Only the browser maps their local serials
across processes. Per-tab title and badge requests share the
worker's result channel with scripting. The browser owns the state
and clears it at navigation. The worker can ask for a tab by number.
The browser filters tab lists and single-tab replies by the package's
grant. Requests to open a packaged page, select a tab or focus a
window travel through the same worker channel. Keep an unanswered
listener distinct from a failed route for both promises and callbacks.
Workers can also contact their own packaged documents. Require a
nested round trip while the original call is pending.
Worker tab transitions use a separate host
command with tab and window numbers and no page metadata.
Use `navigation --extension-worker` for dispatch and teardown.
The browser owns listener routing, identity, origin grants and
revocation. Keep full installed-suite qualification open.

**P2 offscreen documents.** A worker can ask for its package's
offscreen contexts, creation or closure. The browser validates
the grant and owns the hidden process. Use the paired
`extension-offscreen` journey to check blob creation, messaging
and teardown without a tab. Workers can also request a download
from a local blob. The host asks the owning document to read it,
checks the response and controls publication. Use the paired
`downloads.py --extension` check. The host can expose the live
document to its installed worker and route a structured clone
with a transferred port. Exercise that path with the production
helper in `downloads.py --onefile`. This covers one hidden client
per installed package. General service worker clients remain open.

**P1 and P2 script data.** The page facade can copy nested data
objects, arrays and the enumerable own fields of JavaScript maps
under the existing depth and value limits. The installed Allow
Right-Click script returns a fresh map when it restores the page.
Use the native `navigation` test for sharing, rejected cycles and
unread getters. Run the paired `promises` and `extension-scripting`
cases for asynchronous results in both worlds. Keep this distinct
from qualifying a full installed capture with its network requests.

**P2 worker assets.** Run `navigation --extension-worker` and
Manganese's `extension-assets` journey. An installed worker can
fetch a bundled script and receive the original PNG bytes for
an active origin. The browser owns permission and network access.
Other media types, credentials and redirects remain open.

**P2 request observation.** Tag 129 carries a browser-built request
notification into the active extension worker. The paired
`extension-headers` case covers a read-only listener with a host
grant on one of two loopback sites. Request modification, blocking
and responses stay outside this event.

**P2 website messages.** The [static facade](../tools/libweb-probe/README.md)
accepts a browser-selected main-world messaging installer before
parsing. Wire tags 127 and 128 separate enabling the API from
delivery to an installed worker. Pair with Manganese's
`extension-external` case. This covers top-level one-shot
messages. External ports and subframe senders remain open.

**P1 session storage.** The [binding](../tools/libweb-probe/services.rs)
and page protocol distinguish the local and session areas. The
host selects the top-level context. Pair the `navigation` test
with Manganese's `journey.py --case session-storage`. Hydrogen
and direct Ladybird preserve the value on return to an origin
inside a tab and discard it on close. Opener copies, cross-page
storage events and crash restoration remain open.

**P1 Web Locks.** On Manganese `1c6a32ee` two same-origin pages
in different processes both took an exclusive lock. Hydrogen and
direct Ladybird gave it to one. Use [browser arbitration](../tools/libweb-probe/README.md#web-locks)
for separate page processes. Keep grants, callbacks, abort and
promise settlement in the owning VM. Run `journey.py --case web-locks`
in Manganese to check exclusion, close, shared mode, abort and
steal. Worker and remote-frame clients need separate qualification.

**P1 local downloads.** The [static client](../tools/libweb-probe/README.md#local-blob-downloads)
offers blobs created by the current HTTP or HTTPS document over
the sealed page channel. The browser must compare the blob's
origin with the committed document, including its scheme. Keep
destination policy, naming, cancellation and completion in Manganese.
Run its `downloads.py` against Hydrogen r2 and the static page.
Attachment responses, navigation-owned transfers and resumption remain open.

**P1 file input.** The [file control](../tools/libweb-probe/README.md#document-file-input)
accepts one named byte snapshot through a stable document key.
The static request test covers a moved control and a removed
control. Keep multiple files, directories and a desktop picker open.

**P1 HTTPS documents.** The [static client](../tools/libweb-probe/README.md#https-documents)
can commit a browser-supplied HTTPS top-level address and use
same-origin Fetch, XHR and script-initiated document navigation.
Pair `requests --https`, `--https-receipt` and `--https-refused` with
the host transport tests and intercepted HTTPS order. Keep live site
qualification separate from these local conditions.

**P1 HTTP submissions.** The [document POST](../tools/libweb-probe/README.md#document-http-post)
uses typed content and a sealed body for Fetch and XHR. Hydrogen
and direct Ladybird agree on the order update, binary upload,
303 to GET, 307 form replay and empty body in Manganese's
`journey.py --case post`.
Keep navigation, workers and multipart submissions open.

**P1 WebSocket protocol.** Direct Ladybird and Hydrogen agreed on a
loopback upgrade, masked UTF-8 and binary frames, ping and pong,
buffered bytes and close code 3000 with a reason. At Manganese
`7bbe80a9` the page closed with 1006 before reaching the server.
[Socket actions and events](../crates/web-protocol/src/socket.rs)
now carry a document-local serial and up to 4,096 bytes in either
direction inside the existing packet limit. Test with
`cargo test -p web-protocol` inside both CPU and memory limits.
The browser must check state and authority separately. Qualify
the connected worker, rejection and teardown in the paired host.

**P1 image policy.** The [static page](../tools/libweb-probe/README.md#static-page-experiment)
reports a denied off-origin parser image to the browser without
accepting bytes for it. Direct Ladybird loaded a second loopback
origin. Its adapter rejected `Fetch.enable`. Hydrogen exposed the
pause and honored the refusal. The paired Manganese trial blocked
the transfer even on continue or fulfill. Shadowdriver's real
unapproved-image test passed. For desktop qualification, exercise
`navigation --missing-image` and `--frame`. Display an unavailable
image using the engine's fallback, reject unhandled navigation and
continue to refuse incomplete screenshots even after a repaint.
Repeat the PNG failures and OneFile save on the paired host in both
Tinyland and headless mode.

**P1 document navigation.** Hydrogen and direct Ladybird both
reached the second page of the SDK's document lifecycle fixture.
The embedded page stayed on the first. The static [page
client](../tools/libweb-probe/requests.md) now offers a bounded
same-origin path and query to the browser for a top-level GET.
Hydrogen and the direct host followed a clicked link, a location
change inside a click handler and a GET form. The embedded page
stalled on all three after activation. Use `requests --activated` to
check the offer after input and keep an unload prompt blocking.
Reply tags 47 and 48 distinguish push and replacement. Use the
[matching experimental host](https://github.com/laputa-systems/manganese/tree/026ebed7cfc5fd6d4ec0455b8010ffc4654c887b/oracle/harness/engine-page#page-initiated-document-navigation)
to exercise new documents, history, cancellation and origin checks.
The static trial passed those checks and the SDK document-start
isolation test. A hash listener that changes the destination during
a push must invalidate the page. The wire now shares the browser's
refusal of repeated slashes in the path. Prompt handling and
cross-origin navigation remain open.

**P1 live resources.** A timer-inserted stylesheet loaded on both
reference hosts. On the embedded page it stopped at the commit-only
callback. Styles and scripts inserted after opening now use the
[bounded request queue](../tools/libweb-probe/requests.md) with
distinct media types. The wire retains tag 16 for Fetch and adds
45 and 46 for style and script replies to `TakeRequest`. Update the
private Manganese host and C ABI together. Recheck the real SDK's
resource capture. Keep image and frame loads separate.

**P1 request queue.** Shadowdriver submits eight resources at once.
An eight-GET comparison reached every path on Hydrogen and direct
Ladybird. The embedded page dropped the last four. The [page
loader](../tools/libweb-probe/requests.md) can now queue the next
four while preserving four active browser transfers. Keep checking
the real SDK's resource snapshot alongside queue cancellation,
bounded overflow and late completion.

**P1 awaited scripts.** The [page binding](../tools/libweb-probe/README.md#awaiting-promises)
can retain up to sixteen LibJS Promises through collection and
check their results after normal page turns. An already rejected
Promise needs a current realm while the host marks it handled.
Keep the browser and page protocol pinned together. The browser owns cancellation on
detach and replacement. The static browser now passes the SDK's
four-tab render pool. Keep checking rejection, teardown and
capacity in both the facade and the browser. Remote handles and
nested results stay open.

**P1 desktop settings.** Pair the browser with the
[static navigator binding](../tools/libweb-probe/README.md#desktop-settings)
and the matching protocol. The browser can set a viewport, locale
and time zone before page scripts or between turns. The page accepts
a live navigator identity. Check the real SDK's render pool separately
from the existing ten-tab menu crawler.

**C1 child documents.** The [page facade](../tools/libweb-probe/README.md#local-child-documents)
now handles local child painting and focused keyboard input. The
browser can supply a direct same-origin HTML child during commit
using destination 4. Pair the page and browser revisions for this
wire change. Keep sandboxed children, cross-origin frames and
later network navigations outside this trial. The default engine
and protected conformance ledgers are unchanged.

**C1 software canvas.** The [static facade](../tools/libweb-probe/README.md#canvas-replay)
can replay LibWeb's 2D commands on the page thread. The host supplies
zeroed storage for snapshots and the JPEG encoder. The confined
prototype passed the canvas journey and matched all 18 Hydrogen JPEG
exports. The direct host rendered the same drawing but its first
JPEG differed. Repeat on the pinned browser before updating the link
inventory. Keep the host's worker, memory and syscall limits.

**H6 consumer fixture.** The page now has a [binary response
format](../tools/libweb-probe/README.md#binary-wasm-responses) for
Wasm. The Loupe reader from Tansu `2474e363` could already parse a
document with an in-memory module. Loading it through Fetch failed
after a successful HTTP response because the transport required UTF-8.
The joint prototype now matches Hydrogen and direct Ladybird on the
generated loader, module and extracted document. Keep full Wasm
qualification, extension installation and isolation open.

**C1 local history.** The embedded canary exposed a lost renderer
on the first fragment link in DOM Events. The [static page](../tools/libweb-probe/README.md#same-document-history)
now establishes the document's display entry before scripts and
settles local fragment, push and replace steps. The browser can
request a fragment push on an open document, including a blank tab.
The page checks the base URL, runs LibWeb's navigation handlers and
requires a new entry before acknowledging it. Pair the new wire tags
with the host and check Shadowdriver's independent blank tabs.
A blank iframe can
replace its own same-origin entry without advancing joint history.
Rejecting that update had cost two passing DOM fixtures. Keep
cross-document navigation and traversal with the host. The initial blank page in
Hydrogen contributes a separate entry, so compare changes in history
length across the two browsers.

**C1 image delivery.** The static [page facade](../tools/libweb-probe/README.md#static-page-experiment)
accepts a binary image reply during document commit. The caller must
install the decoder before navigation. The host still decides which
requests may run. In [Manganese `e23c37fd`](https://github.com/laputa-systems/manganese/tree/e23c37fd/oracle/harness/engine-page#same-origin-png-files)
`journey.py --case image`
matched a scaled red square. `--case png` matched two CSS boxes for
both an image and a background, including after a repaint. Bad input,
a refused status and a wrong type kept the DOM live and blocked
capture. Both profiles kept all 178 protected web cases. This needs
Manganese's matching static overlay. It covers same-origin PNG files
only. Child documents and the general resource loader remain open.

**C1 in progress.** The [static interpreter](https://github.com/laputa-systems/manganese/tree/15ae419a/oracle/harness/engine-js#static-interpreter) reproduced the 92983 passes and the same 21 failures with the JavaScript JIT compiled out. This is the shell result. The [static page facade](../tools/libweb-probe/README.md#static-page-experiment) at `0120c36` linked into Manganese with one heap and embedded fonts. Manganese [reproduced the static link](https://github.com/laputa-systems/manganese/tree/882a87c9dac8f8d8110e4d833b2d90465fc72214/oracle/harness/engine-page#static-browser) with a 168,287,104 byte musl PIE. It passed six facade checks, seven browser journeys, the ten-tab crawler, both pressure tests and teardown during a pending request. The browser and network roles start without page GC tables. The web sample held at 113/134 scripted assertions and 7/12 CSS relations. These are browser experiments. The [link inventory and replacement order](https://github.com/laputa-systems/manganese/blob/882a87c9dac8f8d8110e4d833b2d90465fc72214/docs/roadmap.md#bringing-the-engine-into-the-browser) cover 737 Ladybird C++ objects, four more in this facade and additional native archives outside the shipping contract. At `e6390ea` the static facade delivers due timers and frames on active page turns. With [synchronous rendering](https://github.com/laputa-systems/manganese/tree/main/oracle/harness/engine-page#static-browser) both profiles passed 127/134 assertions, including both observer documents, with unchanged CSS results. The nine browser journeys include ordered callbacks and an interpreted Wasm function.

At `381614a` the [page lifetime test](../tools/libweb-probe/lifetime.cpp) holds a request across forced young and full collections, then checks the response, DOM, weak maps, registration tokens and shutdown. The [collector review and tests](https://github.com/laputa-systems/manganese/tree/main/oracle/harness/engine-page#collector-and-page-lifetime) exposed retention of weak unregister tokens in LibJS. The patched browser inputs passed the lifetime test, 168 mixed LibGC checks and two smaller reservation cases. The first independent review covered the collector and selected changes. At `add3e92` a page can [request a later turn](../tools/libweb-probe/README.md#static-page-experiment) after an empty request check. The embedded trial completed a timer, two animation callbacks and two successive GETs while the inspector sent no commands. A separate timed abort discarded a late cookie. The browser can coalesce the hint and drops it on navigation. This needs the matching experimental Manganese host. The control still sends idle.

At [Manganese `7bf882a6`](https://github.com/laputa-systems/manganese/tree/7bf882a609d46f2f8d817030a005e3d06a455c8e/oracle/harness/engine-page#static-browser)
the trial excludes camera and WebRTC clients. Vanadium `1e8a707`
linked into a 167,203,240 byte browser. Eleven journeys, the ten-tab
crawler and pressure checks passed. Its shell kept all 92983 passes
and the same 21 diagnostics. Both web samples returned 127/134 scripted
passes and 7/12 CSS relations. The host still needs 728 Ladybird C++
objects. Continue removing unsupported services and review the interface
before H5.

The independent follow-up confirmed that the moving-token and
token-only death tests cover the two earlier gaps. The reviewer found
no additional rooting problem in the selected callback paths. A paused
task could still request immediate turns. That check failed against
`1e8a707` and passed at `1562265`. Twelve runs delivered 97 microtasks
across four turns, each with 35 collections including five young
collections. The [lifetime test](../tools/libweb-probe/lifetime.cpp)
drops the script reference to an active XHR, covers both abort orders
and closes with a request pending. It passed with the mixed GC suite.
In the browser, a new GET after a timed abort completed on the same
page. The independent source review of collector lifetime for one
page per process closed at Vanadium `1562265` and Manganese `7bf882a6`.
It found no remaining lifetime defect in the reviewed paths, including
the scheduler and host callbacks. Recheck collector-facing changes.
Review the full browser interface and qualify the final linked runtime
separately. This review covers neither VM reuse nor the control heap.

At `cdf3c44` the [page facade](../tools/libweb-probe/navigation.c)
reports unsupported child navigation and unavailable CSS images
without publishing incomplete frames. Both capture paths leave zero
bytes and scripts still run. The two browser profiles preserved the
web sample's other results and decoded pixel hashes. Three documents
previously lost the renderer. They now report unsupported and still
earn no credit. Child frames and network images remain open.

The [host transfer test](../tools/libweb-probe/requests.md#concurrent-transfers)
at `efb0cdd` covers four browser-mediated GETs, abort, slot reuse
from a callback and out-of-order completion. The lifetime test
counts outstanding slots before and after closing the page. It failed
without cleanup. In the static build, check state after the last take
and before polling the network. A timer can abort a transfer on a
take. The independent follow-up found no remaining callback lifetime
or cancellation ordering problem in these paths. The browser
completed a local tea order and restored its receipt after restarting.
At `2e22a29` the [static page](../tools/libweb-probe/README.md#static-page-experiment)
runs document-start scripts in order. A microtask and the next script
survive a throw. A timer or frame can use browser cookies and storage
during `TakeRequest` under the same command and serial checks as other
script calls. The focused browser test previously saw `InvalidStateError`
in both callbacks. A sibling page now observes the writes. The
[overlap test](../tools/libweb-probe/requests.md#concurrent-transfers)
checks abort at capacity and consumption of the canceled serial.
The [static browser](https://github.com/laputa-systems/manganese/tree/f5a1765626e3fbd7474f3eab7f4b5e175767ab6e/oracle/harness/engine-page#scripts-at-document-start-and-on-a-timer)
completed both passive and instrumented ten-tab crawls.

At `9d17fa3` the facade validates an entire preload batch before
changing the page. A failed resize restores the old viewport and
scroll offset. The browser matched the original PNG after a refused
capture and matched the live page's four inline fragments for both
an element and its text child. All 16 journeys passed. Both crawler
modes and pressure checks passed with unchanged web sample rows.
The independent source review of the host interface for one page
per process closed here. Reopen it for changes to the reviewed
boundaries. Compiler, sandbox and final runtime qualification remain
open.

At `b618090` the [scroll check](../tools/libweb-probe/scroll.c)
requires a fixed CSS box and four equal text lines. A refusal on
the second fragment fails the call. A new query recovers all four
lines and hiding the box clears both lists. In [Manganese](https://github.com/laputa-systems/manganese/tree/a1602000/oracle/harness/engine-page#request-clients)
removing the Wasm compiler and native request clients left 722
Ladybird C++ objects in the static browser. A refused WebSocket
now reports an error and close, then its handler can fetch through
the browser. The page-linked shell retained all 92983 passes and
the same 21 diagnostics.

At `4ea8eca` the [request fixture](../tools/libweb-probe/requests.md#concurrent-transfers)
accepts a canonical HTTP `localhost` document as well as the IPv4
address. Both completed the four-slot test and the tenth browser
tab completed an XHR and callback on each host. Neither a different
port nor the other hostname can use that origin's channel.
At `8825808` the storage and crawler journeys lost their renderer
when the host lookup ran on a data document. The new `--opaque`
test reproduced the assertion. It now checks the unchanged URL
and opaque origin. The independent follow-up closed for this fixture and the synchronous
public suffix callback. At `3396786` the static `lifetime --hsts`
test also verified a positive preload and an unknown answer before
configuration, for another host and after teardown. The browser
still owns HSTS for real profiles and general network policy.

At `6d8bb47` a [document-start script](../tools/libweb-probe/README.md)
can read its single history entry before parsing. The React 17
TodoMVC bundle exposed the missing entry. The regression reproduced
the same assertion before the fix. The script now sees the same
entry after parsing and the opaque fixture exposes none. A private
static browser link exercised React 17, Vue 3, Svelte and vanilla
JavaScript through submission, completion and clearing. Submission
used scripted events. The host sent real pointer input for the
last two steps.

At `d58a1ce` the [keyboard trial](../tools/libweb-probe/README.md#keyboard-and-text-input)
replaced that scripted entry. The browser focused the field,
inserted text and sent Enter. All four applications passed with
trusted input. A separate page checked split key phases, Unicode,
cancellation and scroll completion on release. A keypress listener
that moves focus still produces a different result in Hydrogen.
The [comparison with the direct Ladybird host](https://github.com/laputa-systems/manganese/blob/b3c87b32/oracle/harness/engine-host/README.md)
also found that the embedded build emitted events for empty
insertion without a selection. Use the donor's selection check
before dispatch. Keep replacement of a selection, including its
events. The protocol and facade must travel together. This remains
a private static trial.

At `2346f74` [Rust reads the live document](../tools/libweb-probe/README.md#reading-the-live-document)
for static page snapshots and listener counts. Both implementations
returned the same 13 records, including an inline style changed by
script and a qualified SVG attribute. Both stopped at each refusal.
Young and full collection preserved the parent across a pending
request. Only the replaced text acquired a new ID on completion.
The static link shed 2,285 bytes of C++ facade text and grew by
75,936 bytes overall. Heap and version queries still use C++.

The [static page facade](../tools/libweb-probe/README.md) now
selects a single thread for style and layout as well as collection.
Without that setting, LibWeb started a helper with three available
CPUs and the page failed its startup check. Manganese's confined
Unicode journey passed with one, two, three, four and eight CPUs.
Both Shadowdriver modes and both pressure controls passed at four.
Keep the single-thread requirement independent of builder affinity.

At `cdb363f`, the complete 93004-case JavaScript report matched `38344ee` byte for byte. The same 28349 passed, 64655 remain unsupported and all 178 protected web documents passed. The protocol now distinguishes local storage reads, writes, quota and denied access within one script turn. The browser owns the committed origin.

The parser accepts all 32 top-level helpers and 116 harness scripts. Core ran arithmetic, a function call and an exception under forced collection. It landed with 1603 passing cases protected and three stressed samples. The other 567 cases [wait](../conformance/waiting.tsv) for named features. Every case runs during acceptance.

At `eedb47b`, 28 of the 32 top-level helpers loaded. Two of the four others belong to excluded suites. The admitted helpers still need classes and async functions. Six of eleven SpiderMonkey helpers loaded. The rest need Float64Array, Symbol.for, destructuring or classes. The first full run had 27643 passes, 4068 failures and 61293 unsupported results, with no regressions, crashes or timeouts. It exposed global and switch binding bugs fixed at `d18ebae` and arrow parameter and declaration grammar bugs addressed at `83dccdd`.

At `2146695` the same full suite had 28091 passes, 281 failures and 64632 unsupported results with no crash, timeout or lost protected pass. Ten former passes were false positives from missing iterator properties. Completing numeric conversion at `a03d8ef` addressed all 174 unexpected BigInt conversion errors. At `8d8d9d3` the suite had 28255 passes, 93 failures and 64656 unsupported results. It gained 164 passes and lost none. Unicode backreferences and mapped arguments were corrected in `86a905c` and `e5e0041`. The arguments and descriptor selection gained 35 passes with no loss. After the property evaluation fixes, `79526fe` passed 28337 cases with eight failures. At `afd5b4e` the full run passed 28349 with 64655 unsupported and no ordinary failures, lost passes, crashes or timeouts. The helper counts were unchanged. The shell tests exercise interruption and fatal signals against both built tools.

Manganese `11299422` exports two [page targets](page-shell.md#grading-a-page). The canary tracks 173804 of 176585 subtests in 1699 DOM and HTML documents and 3492 of 3848 CSS reference pairs. At `cdb363f`, the shell with the pinned Noto Sans face passed the same 178 required reference pairs as `f75a160` and `57dd52e`. It kept all 173 from `7dfb39f` and gained five CSS Box cases. No area passed its full set. The mean of the 30 area scores was 3.53%. The paint control passed. Of the 3848 pairs, 3661 reported unsupported features. Seven observations passed and two missed. The control prevents credit for scripted cases until the upstream harness runs. The shell now handles the reporting callbacks. The script control and all 1699 testharness documents still need more JavaScript, including async functions. Extend both targets across the kept surface.

For W1, use the [area scores](page-shell.md#grading-a-page) and track the number with every applicable case passing. Contracts guard day-to-day changes. A closing area and the release build have to pass the entire applicable set. A missing harness or an unimplemented operation keeps the area open.

The first static page landed at `92b310a`. It parses HTML into cells, applies the cascade, lays out blocks and paints their backgrounds. In a comparison with two fresh Hydrogen profiles, all 23 DOM dumps and 22 supported layouts and pixel buffers agreed. The next full run (`5c8e927`) kept 28349 passes with 64655 unsupported, no failures, timeouts or crashes. At `0c01c2c` the live API exposes all five node kinds. All twelve background clipping fixtures matched layout, DOM and pixels with two fresh Hydrogen profiles. At `f1b98cb` all eight additional block-edge cases matched DOM, geometry and pixels in two fresh profiles. The Manganese font host on `30b82c0` matched ten full frames of text. At `ee5b2e8`, twelve viewport and font-relative length cases matched all 36 outputs in two profiles. At `480207a` documents and elements expose static selector lists and live child lists. The page host and `wsh` now use the same optional font adapter. The live page can report the four CSS rectangles of each visible block. At `4546852`, a full run passed the same 28349 cases as `abc3489` with no ordinary failures, timeouts or crashes. The shell matched Hydrogen on all ten original text frames and 20 more with nested inline content, split text and line breaks. At `a681c2d` the layout keeps individual inline fragments for pointer targeting and client rectangles. All 28 new pixel comparisons and 26 layouts matched Hydrogen. Two widths differed by 1/64 CSS pixel. At `fb4bce6` the host uses linear design advances before rounding to layout units. At `70fbd6a`, a full run kept the exact 28349 passes and 64655 unsupported case IDs from `4546852`, with no failures, timeouts or crashes. The page layout now measures overflow and classic scrollbars. At `78aefc0` the painter can scroll a document without changing layout. Vanadium matched 463 of 693 full frames across two fresh Hydrogen profiles. The remaining differences affect edges of short and clipped scrollbar thumbs. Manganese `a7755d15` uses the request state messages at `0e4f79d` to cancel stalled transfers. At `15aa6a6`, a full run kept all 28349 passing cases from `e5f5438` with the same 64655 unsupported cases and no failures, timeouts or crashes. At `ddff967` the live document and its sealed snapshot share stable node keys. Use them in browser and script bindings before exposing subtree moves. Resolve exact wrapping, scrolling, text quads and fallback faces next. See [live documents](#live-documents) for scripts and the page protocol.

Use checked cell leases as described in [Values](architecture.md#values). At `9501d68` the 24 heap tests and seven documentation examples passed on Threadripper in debug and release with both LLVM and strict Forge. In a disposable copy without the stack scan the same six tests failed in all four builds, including the caller frame, local list, one-past-end and tagged floating-point roots. The independent review still has to cover the current heap, including stack pruning, the borrowed-record queue and arena accounting added since the initial review. The original reviewer reproduced lost unaligned roots and unbounded weak reads before a provider stop interrupted review. Both have regressions. The [stack rule](architecture.md#heap) requires a lease for unaligned storage. Independent review is incomplete and remains required before H4.

Keep the heap fixed at the tested tree `2b9636edf6e8340ed999fa7eb9c2eaad4ddfd59b` until that review closes. `make check-heap` checks the committed tree and rejects local changes under `crates/js-heap`. It runs in `make check`. Remove the guard once the reviewer has signed off, or update the reviewed tree together with any required fixes and repeat the four builds. This is the tree at `9501d68` and `06771e6`. Include the changes since the interrupted review at `06b38c0`. Cover optimized stack scanning and caller roots on both compilers, leases and reentrant marking, weak reads and tables, arena reuse, teardown and outstanding leases. Preserve the existing regressions. Record independent findings and their resolution against this tree before claiming the four pilot lanes.

The numbers crate at `19d134a` supplies BigInt bitwise operations, shifts, exponentiation and exact mixed comparisons. The builtin units still need fixed and precision formatting and comparisons of platform power results with V8. RegExp currently reports unsupported for Unicode sets and properties, Unicode case folding, some Unicode capture identifiers, lookbehind and inline modifiers. Extend the lower crates when needed. Do not implement second versions in builtins.

The product, its scope and the reasons are in Manganese's roadmap, under "Campaign: native engine". This page covers the engine only.

## Resume

1. **Work on Threadripper,** not on the owner's Mac: `ssh josh@threadripper`, then `cd ~/repos/laputa-systems/vanadium`. The pinned sources are in place there and `make check` passes.
2. **Look at the host first.** Other projects share it. `uptime` showed a load of 4,300 one hour and 6 the next. `cpu-slot status` shows free processors.
3. **Run every build and suite inside both limits:**

       agent-admit --memory-max 4G --wait 5m -- cpu-slot run --cpus 4 -- make check

   All agents on the host share 24 processors and 32 GB. Set `TMPDIR` to `.work/tmp` of the checkout.
4. `git pull`, `make check`, then `make next`: it lists the units that can start.
5. Read [Coordinating](coordinating.md). Continue with the first step below that is not done, and keep this page true as you go.

## Decisions

- The product is one static x86-64 executable, with Forge as compiler and Crabc as C library in the end. LLVM and static musl are the start. Manganese's roadmap has the conditions under "Shipping form". So `vsh` stays static, and only `js-heap` may ask the C library for anything unusual, such as where the stack starts.
- The engine replaces both V8 and Blink. It has no V8 C++ API.
- JavaScript follows V8 15.6.75.27, the version in the Hydrogen oracle. DOM, CSS and layout follow the standards. Check kept operations with native tests, page contracts and their actual clients. Keep the full web-platform-tests target for comparison.
- Interpreter first. Preserve the [execution contract](architecture.md#execution-tiers) for later tiers. Qualify a compiler only if measured sites need one.
- While there is no compiler, renderer processes may not map executable memory.
- The engine reaches the system only through its embedder. Between processes there is one typed protocol, and the browser side treats every message as hostile.

## Steps

| Step | Result | Stops for owner |
|---|---|---|
| H1 | Harness, pinned sources, tables and controls | done |
| H2 | Architecture contract, reviewed by a second strong agent | accepted |
| H3 | [The core](#h3-the-core), by strong agents | done |
| E1 | [Select the engine for integration](#engine-selection) | C selected 2026-12-27 |
| C1 | Link the interpreter statically, then the page. Identify and replace dependencies outside the shipping contract | Any change to the shipping contract |
| H4 | [Pilot](#h4-the-pilot) for the independent runtime, parked. Review the chosen collector and host interface before scheduling donor work | Only after a second pilot failure |
| H5 | Every admitted test262 case; add V8's mjsunit as a second suite; run test262 once with `vsh` linked to Crabc | |
| H6 | Intl for en-US, then Wasm | |

The pilot passes when 8 of 12 units land, no landed case is later lost, the coordinator edits no worker code and review finds no gamed result. Otherwise fix the briefs or the crate borders and repeat once. After a second failure, stop for the owner. If it passes, go on.

DOM, CSS and layout are steps W1 and D1 in Manganese's roadmap. They use this repository and this loop.

### Engine selection

**2026-12-27. Keep Manganese's host and integrate [Ladybird at the
comparison pin](https://github.com/LadybirdBrowser/ladybird/tree/1f8ec02e2e85d75e49e53f60400306f667f28ce9)
as one engine.** Keep LibWeb, LibJS, LibGC and LibWasm together. They
share object identity, tracing, callbacks and a live document. The
browser already owns the network, storage, profiles and process policy.
The [reduced fork](https://github.com/laputa-systems/manganese/blob/main/docs/roadmap.md#engine-selection)
would have to supply those contracts again. The independent engine would
need to recover over 64000 more JavaScript passes and still wire them
to the web platform. C is the best current estimate of the shortest path.
The cost of removing its native dependencies could change that estimate.

Manganese's current results for the [four builds](https://github.com/laputa-systems/manganese/blob/main/docs/roadmap.md#engine-selection)
use Ladybird `1f8ec02`. The LibJS interpreter left 21 of 93004 cases
failing with the same helpers, modes and negative phases. These are
experimental results. Keep all failures and keep the control ledger.

With the system allocator, Manganese sent sealed HTML, evaluated
JavaScript, verified live node identity and layout, read back Unicode
edits and delivered trusted clicks. The worker returned the clicked
text and acknowledged shutdown. The test used the production syscall
filter with an experimental 384 MiB no-swap memory charge limit for
the whole group. The normal virtual address limit cannot accommodate
LibGC's reservations. Two frames matched exact color samples with the
upstream compositor in a standalone run. The confined frame request
timed out after a denied thread creation.

Synchronous recording and local replay on the page thread returned
five sealed frames under the filter, including text and transparency.
At `2f8aec8` the experimental page takes a browser-supplied identity
and canonical loopback URL. It accepts one same-origin GET to `/next`
at a time. Checks reject a different port or query. Manganese's browser
served the page through its network service, delivered trusted input
and captured the changed page after the response and its microtask.
The ASCII version passed on both browsers. Only the embedded build
could also capture the Greek text. In the ten-tab test the first
inline script read `complete` instead of `loading`.

At `c2a849f` the wrapper sets the loading state before parsing HTTP
input. LibWeb delivers the later events. The adapter also returns
primitive completions, plain objects with primitive fields, heap
counts and a live DOM tree. A change of tree or text version requires
a new baseline. Preparing the SVG sheet before confinement fixed a
timeout on the select control. The combined browser matched all 19
local pages twice. The control matched 17. On navigation away from
a pending request, both browsers reported cancellation with the
original ID and discarded its late cookie. Both retained the cookie
on normal completion. The first missing crawler operation was `Viewport`.

At `b8f0bc2` the facade exposes the same viewport to script, painting,
hit tests and the browser. Whole-document capture preserved the viewport
and was byte-identical before and after scrolling. The facade accepts
browser answers for localStorage, cookies, linked styles and scripts.
The first stylesheet attempted to start a thread under confinement.
Running the work on the page thread and queuing completion on the
existing event loop let the unchanged Shadowdriver crawler finish twice.
It tested delayed and aborted requests, below-fold interaction, ten
independent tabs, teardown and a profile restart. At the first ten-tab
sample the page processes including the blank page used 115.2 MiB
anonymous RSS against 62.9 MiB for the debug control. This excludes
shared libraries, other file-backed pages and the browser process.

The experiment retains the syscall filter. LibGC reserves 32 GiB for
the cell region. Even its minimum 16 GiB primitive cage has a separate
32 GiB guard. The charged trial leaves those reservations intact.
It cannot demonstrate a fit under the normal 384 MiB address limit.

At `3914425` the probe asks for one GC marker. The matching Manganese
overlay runs LibGC's deferred block reclamation on that thread too.
A 24 MiB allocation had tried to start a worker under confinement.
With both changes the ten-tab crawler passed under a 256 MiB pool,
a 64 MiB leaf per renderer and a separate address growth limit.
After filling 2, 8 and 24 MiB arrays, a 60 MiB fill exhausted one
leaf. The browser reaped that page, kept its siblings and loaded a
replacement. These limits are a local test configuration. The
production memory policy and independent collector review remain open.

Publish both SVG and MathML user agent sheets before confinement.
This let the pinned WPT `dom/nodes/Attr-prefix.html` return all six
passes through the browser where it previously timed out. New child
contexts still need host support. A fresh environment ID requested
entropy after confinement in `dom/abort/abort-signal-timeout.html`.
No permission or protected case changed.

#### Integration gates

1. **C1, static interpreter.** Start with Manganese's graded LibJS
   executable. Link it without the dynamic loader on x86-64 musl,
   measure what the linker retains, and exercise the same cases in
   the same modes. Report C++ and generated bindings separately from
   Rust. Retain the 21 known failures until resolved case by case.
   A static link with C++ is useful experimental evidence only.
2. **C1, static page.** Repeat for the confined renderer. Preserve the
   single typed protocol and Manganese's authority over every service.
   Reproduce the local pages, browser journeys and pressure tests.
   Replace native dependencies in order of what the executable uses.
   Keep a reproducible pin, notices, applicable upstream tests and
   a small, reviewable patch set. Try replaying it on a second revision
   before budgeting routine updates. Require the same source and target
   checks under LLVM and strict Forge for any proposed shipping code.
3. **H5 and H6, selected runtime.** Freeze the candidate heap, review
   roots, barriers, weak references, allocation, teardown and FFI with
   an independent reviewer, and check collection under both compilers.
   Review the browser interface as well. Only then dispatch bounded
   integration units. Grade the actual candidate with the current
   harness and protected IDs. Run mjsunit, Intl, Wasm and the Crabc
   trial on that runtime. A shell score cannot qualify the page.
   W1 and D1 still require applicable cases and real clients.
4. **Reconsideration.** If the native replacements would require
   rebuilding the engine, compare the measured work to porting
   separable components to the control. Reopen the fork only for
   a demonstrated need for its browser services. Restoring the
   independent implementation path still requires the frozen
   `js-heap` review and original H4 pilot. No collector inherits
   the other's review.

Keep the H2 control, ledgers and shipping requirements intact during
this work. No dynamic libraries, extra C++ components, executable
mappings or second runtime are approved for the product.

### Web qualification

The [contract list](../conformance/web-contracts.tsv) protects the five
CSS background, five CSS Box and 168 CSS Color passes above. `make contracts`
runs them with the original controls. The full target stays pinned.
Of its 177296 requirements, 173804 depend on the upstream script harness.
Range and Selection alone account for 78445. A count of assertions
does not measure completed operations. Follow the
[coordinator rules](coordinating.md#tables-in-conformance) to extend
the list. The first areas still need coverage beyond these regressions.
The other 27 areas do not yet have a contract.

### Static documents

The first CSS Box run stopped before layout on all 16 tests. Inline defaults and explicit display for unknown elements now let five margin-trim pairs match. The other eleven pairs are still unsupported. Metadata links and attributes, inline style parsing and color syntax affect many areas. Split the shared work before the area units. The [area table](../conformance/web.tsv) records who investigates canary results. Accept each area unit after reviewing the kept algorithms, contracts and consumers in [coordination](coordinating.md). `make qualify-web` requires every area unit and a fresh pass on every applicable case in every area before release. The smaller protected set runs on ordinary landings.

- `web-markup` handles head metadata and link relations, attribute tokenization and serialization, including hyphenated names, quoted and unquoted values, comments and character references. A non-stylesheet metadata link must never trigger a stylesheet request. Preserve unsupported results for unimplemented behavior. Test DOM round trips and resource requests.
- `web-colors` implements named colors and the absolute sRGB, HSL and HWB functions in CSS Color 4 for the existing cascade. Test both syntaxes, bounds, hue units, invalid input and alpha. Verify representative colors against Hydrogen.

Metadata and character references landed at `bd2fbc4`, colors at `5d6f921`. Hydrogen and the pinned standard differ on three HWB samples. Follow the [CSS conversion](https://www.w3.org/TR/css-color-4/#hwb-to-rgb) and the [WPT rounding expectation](https://github.com/web-platform-tests/wpt/blob/ce7ec4ba11aa2ceac6c330dbde92af3caa1494bc/css/css-color/parsing/color-valid-hwb.html#L47-L50). The equivalent RGB literals agreed across engines.

The CSS box references reach seven length errors and nine HTML element errors after those changes. The larger corpus also uses attribute and structural selectors. Extend these shared parts of style resolution before adding new kinds of box.

- `web-lengths` parses absolute units, resolves sums of lengths and percentages at the containing block and handles the range rules of CSS math expressions. Check definite and indefinite heights, negative margins, clamping, invalid syntax and bounded work.
- `web-selectors` adds attribute and structural selectors for HTML elements. Test specificity, attribute quoting and comparison flags, element sibling positions, nested chains and work limits. Unsupported selector syntax must stay visible.
- `web-flow` parses and serializes headings, lists, phrasing elements and line breaks. Check implied closures, whitespace, escaping, void tags and nested markup. Preserve the block path. Report unsupported layout for visible elements that still need inline formatting, different default styles or list markers.

### Live documents

A document assigns creation numbers once. A preorder position in a DOM
or layout snapshot only identifies a node in that snapshot. Before a tree
can change shape, switch JavaScript wrappers, retained selection, event
targets and debugger bindings to stable identity. The browser must reject
duplicate or out-of-range keys and expire bindings on navigation. Test an
insertion before a saved node, removal, reattachment, two sessions and
collection before exposing structural edits.

At `15aa6a6`, after adding read-only arena accounting, the full
JavaScript run had the same 28349 passing and 64655 unsupported IDs as
`e5f5438` and `70fbd6a`. There were no failures, timeouts or crashes.
The independent collector review is still open.

Manganese `81ff615a` uses the page protocol at `fb3aa78`. It starts a filtered page, submits HTML and asks for a DOM dump and a frame. The first version parses the document again on each request and has no execution context for CDP. Keep one document per page and preserve script state across calls.

- `web-realm` connects a live document to a JavaScript realm. Expose browser globals and the first read-only DOM bindings. Check identity, document queries, error recovery, script jobs and collection between calls. Keep shell-only globals out of the page.
- `web-evaluation` extends the page protocol for a bounded script evaluation with a primitive result or an explicit failure. Keep the source and string results in sealed attachments and preserve UTF-16 code units. Test direction, lengths, tags and reply matching.
- `web-depth` removes the 64-level document restriction. Test the full parse, serialize and layout path with 3000 nested blocks and 2000 siblings, under a small stack, while keeping a finite node and work budget. Invalid tree relationships must return errors.

Evaluation messages landed at `69cc517`. At `5ddcc05`, the 3000-level document round-trips and renders on a 256 KiB stack with 2000 sibling leaves. Hydrogen flattens this HTML at 511 levels. Keep all levels for the live DOM. See the reproduction in `41cb9a4`.

The first live page landed at `becc1ea`. The new shell-independent initialization keeps test functions off the window. JavaScript can read elements and titles. Repeated frames share the style sheet. A full run kept 28349 passes but timed out on `test262/staging/sm/expressions/nullish-coalescing.js#sloppy`, including the isolated retry. The test calls its assertion function 1.3 million times before reaching unsupported eval. Frame reuse at `e100d30` lowered the median across modes from 6.45 to 5.69 seconds. A full stock run at `1bc686c` with the original limit passed 28349 cases with 64655 unsupported and no timeouts, crashes or failures.

- `web-styles` respects CSS strings in rule scanning and comment handling. Reset the matching and inline style budgets per layout while preserving aggregate limits for each sheet and frame. Script and metadata elements are hidden by default.
- `web-attributes` adds live attributes on existing HTML elements. Check identity and changes to id lookup, attribute order, serialization and rendering across collections. Bound mutation memory and reject changes requiring resource loading or active content until the host can honor them.
- `web-scripts` runs inline classic scripts at their actual position during parsing, with jobs drained between scripts. Test script text, DOM visibility before and after insertion, error paths and retained globals. External scripts and other unimplemented modes must still report unsupported. Do not inject any test source into the engine.

Inline classic scripts landed at `1bc686c`. The parser exposes a partial document at each script, drains jobs before continuing and keeps the realm alive for later evaluations. Attribute writes update subsequent layouts. The matching and inline style budgets reset for each frame.

- `web-resources` loads parser-blocking external classic scripts through the existing host, shares their realm with inline scripts and accounts for resource bytes and work. Keep shell-only resources out of ordinary pages. Test errors, execution order and interruption.
- `web-inspection` adds typed document title and serialization requests and a primitive thrown-value reply. Check versioning, direction, bounds, UTF-16 attachments, exceptional values and reply matching. A browser must never execute page code to discover the document title.
- `web-queries` exposes the same document title to the embedder and scripts from the live DOM. Expose parent, child and sibling element navigation on that tree. Check identity, missing nodes, wrapper reuse, order during parsing and collection.
- `web-borders` adds solid borders to the existing block flow. Test cascaded shorthand and longhand values, box sizing, margin collapse, clipping, paint order and scale. Compare geometry and pixels with Hydrogen.

The first case of a nested exchange is the parser waiting for a script or style sheet. The browser owns the base URL, response policy and resource limits. The page supplies just a reference and destination. Support one blocking request at a time during the commit. Reject unexpected messages and repeated numbers before acting on them. A resource reply does not complete the document request.

- `web-fetch-messages` defines typed resource requests and success and failure replies. Validate the commit and resource numbers, destination, reference, returned path and sealed body length. Exercise malformed data and attempts to use one request's reply for another.
- `web-embedder` supplies the resource destination to the host and exposes the live document title to the embedder. Test both destinations, the absence of side effects when reading titles and error propagation in the shell.
- `web-selector-api` shares selector parsing and matching between the cascade and the DOM. Test document and element queries, matching, tree order, scoping and error paths. Hold a wrapper across collections and attribute changes. Limit total work per query.

At `0bd8272` the browser can supply a classic script or style sheet and read the live title independently of any script-defined getter. Five solid border cases matched both fresh Hydrogen profiles for DOM, boxes and every RGBA byte. See the fixtures in the commit adding these units. The full page gate has four passes out of 177296 required cases, with no invalid or unproven results. No testharness report is available yet. Both CSS data URL cases that failed with a path error now report unsupported.

- `web-preload` runs browser-provided main-world initialization scripts on the empty document before parsing. Check execution order, globals shared with inline scripts, title and body visibility, exceptions, jobs and bounds. Keep these out of the page shell.
- `web-preload-messages` allows the browser to supply bounded UTF-16 source before commit. Match the acknowledgement to that request only. The page must refuse installation after commit.
- `web-lines` lays out lines of normal-flow text using font metrics and shaped runs supplied by an embedder. Paint coverage masks at the right point in box order. Test spaces, line breaks, baseline and wrapping, clipping and work limits. The engine may neither read files nor substitute dummy glyphs in production.
- `web-text` supplies the font interface to callers of the live page and verifies rendering from parsed documents. Manganese provides the font faces, shaping and glyph masks.

- `web-dom-errors` implements catchable DOM errors for [invalid attribute names](https://dom.spec.whatwg.org/#valid-attribute-local-name). Distinguish the [exception](https://webidl.spec.whatwg.org/#idl-DOMException) from an engine limit and from unsupported operations. Preserve the reasons for missing features. Test recovery and reentrancy.
- `web-interrupt` reports cancellation as its own page outcome. Check the script, job, loader and shell paths and keep the signal exit contract.
- `web-execute` supports automation commands whose result is discarded. A document-start script run immediately on an existing page can return any object. It should not have to serialize that object or retain a handle. Cover the acknowledgement, exceptions and wrong replies.

At `f748a2d`, the full script suite passed 28349 cases with 64655 unsupported and no timeouts or regressions. Manganese `f99049b5` uses the preload and immediate execution messages. The live page supports a host-supplied default Roman font at scale one. The test shell still has no font host. Invalid attribute names throw a catchable DOM exception.

The browser needs to inspect live nodes without invoking page-defined getters or parsing another DOM from HTML. The document is currently append-only. Its indices identify nodes only within one loader. The browser owns external handles and must invalidate them on replacement.

- `web-node-messages` adds a bounded tree snapshot, a scoped first-selector query and outer HTML for a single node. Match all replies to requests. Bound the number of nodes, strings and attributes as well as the sealed byte size. Reject invalid preorder, extra roots and invalid text before using a snapshot.
- `web-document-view` supplies those three operations from the live document. Use the existing CSS selector matcher and HTML serializer. Test document order, escaping, updates, limits, cancellation and absence of script side effects.
- `web-form-markup` parses ordinary forms and their labels, inputs, buttons and text areas. Check nesting, void elements, raw text, escaping and script visibility. Keep unsupported controls and active behavior explicit.
- `web-sizing` implements minimum and maximum dimensions and their logical equivalents for horizontal left-to-right blocks. Include cascade order, percentages, box sizing, conflicting constraints and margins. Compare box geometry with Hydrogen.
- `web-ink` converts grayscale mask coverage for the actual foreground before compositing, following the pinned [Skia mask gamma](https://skia.googlesource.com/skia/+/aa789d9bd566b9865add4070dc6777b3266c64e9/src/core/SkMaskGamma.cpp). At `bf3f56f`, the native host placed glyphs correctly but omitted contrast and gamma. Compare colored text and fractional positions as well as black on white.
- `web-block-edges` adds horizontal left-to-right logical margins and padding, including shorthands and their interaction with physical edges. Implement block-axis `margin-trim` for supported normal-flow blocks, including collapsed margins and empty children. Use the CSS box references to distinguish missing layout from incorrect results.

- `web-cancel` Poll for cancellation before evaluating each script. Carry a distinct interruption over the page protocol. A shell host that cancels without delivering a signal gets status 130 and no partial answer. Preserve signal termination for real interrupts. Document the assumption that both protocol peers run the same executable.
- `web-node-api` Expose Node identity and read-only tree navigation for Documents, Elements, Text, Comment and DocumentType. Reuse the wrapper cache for every kind. Include nodeType, nodeName, ownerDocument, isConnected, textContent, parent, first and last child, adjacent siblings, contains and getRootNode. Check receiver validation, parser order and reachability across collection.
- `web-background-clip` Implement the border, padding and content boxes of background-clip for solid colors. Account for shorthand resets, root and body propagation, transparency, asymmetric edges, scale, clipping and rounding. Keep images, unsupported layers and text clipping explicit. Compare with Hydrogen.

- `web-font-leaves` Move the raster, shaping, glyph outline and mask libraries and the Roman font adapter from Manganese de89003c. Keep the Apache-2.0 license, exact dependencies and interfaces. Keep font selection and bytes with the embedder. Test the adapter under the existing page limits. Manganese will consume the landed libraries in place of its copies.
- `web-viewport-lengths` Resolve viewport width and height units, their logical equivalents and minimum and maximum dimensions for the actual viewport on each layout. Include fractional sizes, reflow, percentages and calc. Admit em and rem for the supported default font while keeping other font metrics explicit.
- `web-node-lists` Implement querySelectorAll on documents and elements with a static NodeList, and live childNodes with stable identity. Include length, item, indexed access, forEach and iteration. Exercise live parser growth, mutation, scoped matching and GC stress.
- `web-image-markup` Parse the common replaced HTML elements, including picture and source, img, canvas and iframe fallback content. Verify serialization and DOM retention. Keep actual resource, browsing context and rendering requirements explicit.

- `web-shell-font` Accept an optional explicit --font=FILE in wsh. Read one bounded regular font supplied by the operator outside the document loader. Use web-font for both geometry and pixels. Share one-shot and live layout, keep the no-face path and preserve the other shell modes. Test unsupported font data, file boundaries and cancellation.
- `web-inspection-bounds` Enforce the full snapshot byte limit including record overhead when copying the live tree. Keep one source of size accounting. Poll on large serialized raw text and comment runs. Test the tight byte boundary and preserve Hydrogen's leading newline behavior for textarea.
- `web-box-messages` Request a bounded layout snapshot at one CSS viewport and return sealed box geometry. Preserve node identity and the order of the tree. Include border, content, padding and margin rectangles. Bound dimensions, coordinates and bytes, rejecting invalid replies.
- `web-box-geometry` Expose the four CSS box rectangles for each block in a layout. Use the actual used edges after sizing and collapse. Compare against DevTools on Hydrogen for asymmetric, fractional and negative edges and reflow. Keep hidden elements absent. For the top-level div in the Hydrogen example below, check all four rectangles before and after a resize.

At 800 by 600, use a standards document with a body containing `<div id=t style="margin:11px -12px 1px 3.5px;padding:8px 2px 3.5px 7px;border:2px solid;width:100px;height:21.5px">Hi<!--yo--><b>here</b></div>`. Hydrogen's `DOM.getBoxModel` gives the following left, top, right and bottom coordinates. The block size does not depend on its text here. The content quad from `DOM.getContentQuads` covers the border box.

| Box | Left | Top | Right | Bottom |
|---|---|---|---|---|
| Content | 20.5 | 21 | 120.5 | 42.5 |
| Padding | 13.5 | 13 | 122.5 | 46 |
| Border | 11.5 | 11 | 124.5 | 48 |
| Margin | 8 | 0 | 112.5 | 49 |

- `web-test-report` Handle Request::Run in the page engine. Run trusted host scripts only at the requested classic script destination in test mode, with a private publish binding and bounded, cancellable event delivery to the host. Test the existing shell reporter, incomplete and duplicate reports, and isolation from ordinary page code. Keep the real testharness.js unmodified and expose remaining engine gaps.
- `web-inline-flow` Flow plain nested inline text with the surrounding line, keeping collapsed spaces and wrapping across element boundaries. Support explicit breaks and hidden descendants. Preserve inherited ink, block geometry, cancellation and size bounds. Reject unsupported inline decorations or formatting without inventing block boxes.
- `web-font-interface` Preserve structured font parse errors until the host boundary. Keep the page error contract and distinguish missing glyphs, scale and draw failures where available. Document public contracts and add useful Debug views and invalid input tests for the font leaves.
- `web-raster-input` Bound operation allocation during serialized paint replay before growing the command list. Keep the frame and display list formats distinct. Test valid bytes, exact limits, malformed and truncated operations, and unchanged output. Document public error contracts.

- `web-dom-events` Implement EventTarget listener registration and removal on nodes and the document. Expose trusted embedder dispatch to a live element by tree index for mousemove, mousedown, mouseup and click with client coordinates, button, buttons and detail. Deliver target and bubbling callbacks with the correct receiver, cancellation and propagation semantics, preserving listener identity and snapshots under changes and GC. Add a read-only readyState, initially loading, and an explicit embedder transition to complete after parsing. Do not invent page progress from a script.
- `web-pointer-messages` Encode and validate mouse input and an acknowledgement. Include bounded finite CSS coordinates, viewport, move, primary press and primary release with click count. Let the page compute targets. Acknowledgement only describes processing. Reserve no authority for the page to grant a gesture.
- `web-request-queue` Provide asynchronous XMLHttpRequest for text GETs. Keep a private bounded per-window pending queue with traced callbacks. Expose take and completion operations to the page loop. Queue only after send. Complete later with status and text or a network error. Include abort, exception and cancellation tests, and keep unsupported options explicit. The engine has no network access. Provide public Page operations for the host, including a serial to match replies and reject stale completions. Use the page realm and run microtasks after callbacks. No promises are required for XHR.
- `web-live-input` Finish loading a document in its own realm. Dispatch mouse events using current layout, generating a click for a primary press and release on the same element. Drain microtasks, respect cancellation and test a DOM change followed by fresh layout. Do not confer browser permission on the target.
- `web-shell-options` Describe required and optional flags once for parsing and help, including the one-use font path. Cover duplicate and missing arguments and explicit help in parser tests.
- `web-async-messages` Let the browser take queued asynchronous requests and deliver completion or failure separately. Give each request a nonzero serial scoped to the page. Use bounded GET references and sealed response bytes with validated status. Keep the blocking parser protocol unchanged. Test invalid frames and size limits.

- `web-window-stack` Run the shell page on an owned thread with a known stack as vsh does, keeping signal ownership in the initiating thread. On Threadripper with stock Rust and strict Forge a direct command silently missed the id in <body><script>document.body.id='changed'</script> while the same engine on a test thread changed it. Exercise the executable, cancellation and failure propagation. No resource or signal bypass.
- `web-fragment-positions` Retain inline fragment boundaries needed for Hydrogen subpixel placement. The full frames of the following three divs differed after the inline unit. Each flattened control matched. Compare both before and after, including collapsed spaces, shaping across spans and fractional origins. Keep the ten original text controls exact. No per-fixture logic.

```html
<div>f<span>i</span> <span style='color:red'><data>red</data> words</span> end</div>
<div><span>Some <span> nested </span> <time> words</time> <span> from</span> markup.</span></div>
<div>A <span style='display:none'>no</span> B <br>  C <span> D  </span>  E</div>
```

Use an HTML doctype at 800 by 600 with the default face. On the last line the left edge of E is 38.125 CSS pixels. Hydrogen gives the preceding fragments widths of 14.28125 and 15.84375. Accumulating the unrounded advances gives 38.112, on the other side of the nearest quarter-pixel boundary. Verify the rounding rule across independent examples before adopting it.

- `web-character-data` Update the data of existing Text and Comment nodes through data, nodeValue and textContent. Keep node identity, wrappers and live lists intact. Conversion may execute script and collect before the write. Account for growth, lifetime and serialization limits. Test nullish conversions, multibyte text, length in UTF-16, exceptions, invalid receivers, repeated edits and a fresh inspector snapshot. Surface any unsupported code units explicitly. Replacing an element's children remains a separate operation.
- `web-color-spaces` Extend CSS color() to predefined RGB spaces and XYZ, including chromatic adaptation where required. Use CSS Color 4 as the reference. Keep sRGB and linear sRGB exact. Check neutral points, saturated colors, percentages, negative channels, alpha, invalid syntax and nonfinite values. Avoid claiming out-of-gamut parity where clipping and gamut mapping differ. Compare the result with Hydrogen for in-gamut colors including css/css-color/a98rgb-001.html.
- `web-inline-boxes` Compute client rectangles for supported inline nodes. Retain each fragment's bounds for hit testing, including multiple lines, collapsed whitespace, nested spans and ligatures. Use the union of nonempty rectangles for one box model. Never hit the empty space in a union. Keep block geometry and all text pixels exact. Compare viewport-relative element bounds and mouse targets with Hydrogen. Bound the work for long lines and deep nesting.
- `web-document-counts` Provide a non-scriptable count of live event listeners on this document and its nodes for Memory.getDOMCounters. Read internal registrations, respecting once, duplicates, removal, collection and listener mutation. Count all document nodes including whitespace. Use a bounded standalone counters request and response, with checked nonzero document node count. Do not serialize the tree to count it. Reject malformed frames and test a new document and an ordinary registered listener. Mark the DOM event re-export doc(inline) with the new query.
- `web-window-events` Support window event listeners through the shared EventTarget implementation. Run readiness in order after parsing, including interactive, DOMContentLoaded, complete and window load. Test listeners, capture and bubble on Window, listener counts, trusted targets, job checkpoints, exception isolation and cancellation. Preserve the single realm and the pending request queue. Test an application that binds input after DOMContentLoaded. External parser resources must finish before completing the load.
- `web-shell-interrupt` Keep SIGINT synchronized to the inotify script read and child exit. Replace fixed sleeps with deadline-aware waits as used by the shell tests. Preserve prompt failure on early exit, bounded drain, exact termination signal, diagnostics and cleanup. Mark the Linux test boundary.

- `web-fragment-queries` Add typed HitTest and ClientRects queries for the inspector. Each specifies the viewport and a CSS pixel or nonzero element number. Return an optional nonzero node or a sealed sequence of viewport-relative rectangles. Use the box coordinate limit and cap the count. Support an empty result for hidden content. Check bounds, lengths, message direction, correlation, malformed attachments and round trips. Keep ordinary box snapshots small. Keep the first sentence of validate_completion on one line.
- `web-font-advance` Resolve the excess or missing 1/64 pixel at exact design advances in Noto Sans. At 16 CSS pixels Hydrogen measures the single words aaee, accs, cccm, ehim, ccmo, mooo and three as 36, 32, 38, 38, 40, 44 and 40 pixels respectively, each plus 1/64. Check linear metric scaling before pair positioning. Test repeated words, kerning, ligatures and rounding at wrapping boundaries. Retain the 30 earlier text frames. Never select behavior by font or word.
- `web-scroll-extent` Compute desktop document and client extents for normal flow, including overflow from paragraphs, nested blocks and margins. Keep document-space layout independent of integer scroll offset. Solve scrollbar feedback in bounded passes. At scale one Hydrogen reserves 15 CSS pixels per classic scrollbar. Check both axes, zero and fractional boxes, nested overflow, wrapping, viewport units, tiny viewports and exact fits against the reference. Preserve explicit unsupported results for callers without scroll painting. Keep bounds, cancellation and fragment limits.
- `web-color-lab` Support absolute lab(), lch(), oklab() and oklch() colors. Share conversion, hue, alpha, component parsing and gamut handling with color(). Check percentages, missing components, negative and out-of-range values, hue units, malformed tokens and nonfinite channels. Compare in-gamut samples with Hydrogen and the CSS Color 4 reference pairs. Do not imply support for relative color syntax.
- `web-selector-functions` Implement :is(), :where() and :not() in the shared selector matcher. Preserve list nesting, quoted delimiters, specificity, scoping, sibling and ancestor semantics. Distinguish forgiving lists from invalid selectors and unsupported features. Bound recursive parsing and matching across alternatives and nested functions. Test both DOM queries and style selection against Hydrogen.
- `web-select-markup` Implement ordinary select, optgroup, option and datalist parsing including optional end tags, text, disabled and selected attributes. Verify DOM and serialization against Hydrogen with unexpected children, nested controls, missing closes, scripts and surrounding forms. Reject unsupported insertion modes without losing recovery, depth bounds or cancellation. Keep control behavior and native widgets separate.
- `web-scroll-messages` Define a bounded page viewport query and requests for absolute scrolling and for revealing a given element. Return document extents, visible extents and the resulting CSS pixel offset as one checked reply. Validate extents against the requested viewport, arithmetic, bounds, offsets, nonzero identifiers and request correlation. Keep offsets page-owned. Reject invalid frames and test both axes, bar feedback, no overflow and boundaries.
- `web-scroll-paint` Paint a clipped window of an existing document layout at scale one. Never allocate a document-sized surface. Translate boxes, backgrounds, borders and glyphs together and clip ink to the client area. Paint the classic desktop scrollbars with measured geometry and colors. Compare against Hydrogen at the start, middle and end, on both axes and on tiny viewports. Repeated scrolling must preserve the original layout.
- `web-page-scroll` Give each live page an independent viewport offset with metrics, scroll and reveal operations. Reuse document layout for a pure scroll. Clamp after mutation or resize and reset on replacement. Read geometry, hit targets, mouse coordinates and pixels from the same view. Verify fully visible, partially visible, oversized and hidden targets against Hydrogen. Preserve the unscrolled shell reference and fail explicitly for unsupported modes.
- `web-request-abort` Expose whether a taken text request was aborted or reopened so the browser can cancel the transfer and suppress response side effects. Check only a specified in-flight serial, reject stale or untaken serials and keep the usual single completion to release the slot. Add typed CheckRequest and RequestState messages with request and serial correlation. Exercise abort, reopen, live, stale, cross-page and duplicate cases under collection.

- `web-inline-fit` Match Hydrogen’s one layout-unit allowance at an inline break. Test widths exactly equal to and 1/64 and 2/64 CSS pixel below the measured advance. Cover joined shaping, spaces, nested spans, ligatures, fractional origins and whole words. Preserve glyph positions and line widths. Keep all earlier full-frame controls.
- `web-content-quads` Expose bounded inspector geometry separately from CSSOM client rectangles. Preserve per-text and per-line quads in content order within an inline, including empty children and line breaks. Check collapsed whitespace, hidden children, split ligatures, boundaries and a block with inline descendants against Hydrogen. Compute the inspector union using the same fragments, including zero-width breaks. Keep CSSOM and hit testing stable.
- `web-selector-siblings` Implement adjacent and subsequent sibling combinators in the shared selector engine. Use real element siblings, including in lists and functional pseudo-classes. Exercise compound selectors, comments, nested descendants, scope, invalid sequences, specificity, dynamic mutation, static lists and cascade. Charge work even on failed searches and avoid recursive tree walks.
- `web-system-colors` Add the CSS Color 4 system palette and deprecated equivalents for the default light desktop theme. Check standard mappings, aliases, alpha, ASCII case and invalid input against computed values from fresh Hydrogen profiles. Treat system colors as values of this fixed theme and keep unsupported modes explicit.
- `web-feature-queries` Process bounded declaration conditions in CSS @supports using the actual declaration parser. Respect quotes, comments, nesting, source order, specificity, negation and same-level conjunction or disjunction. Keep valid but unimplemented features explicit, distinct from known invalid values. Reject mixed connectives without grouping. Test work, bytes, nesting limits and CSS Color reference cases.
- `web-heap-usage` Define typed page operations and replies for inspecting JS heap usage and requesting a collection at a turn boundary. Validate used and allocated byte counts and correlation, direction, length and operation. Keep protocol tests independent of a running collector. No changes to heap implementation or collection policy.
- `web-navigator` Expose a stable per-window Navigator and an embedder API for its userAgent, platform, language and languages. Use a typed immutable input before document scripts and permit updates for the live window. Keep the identity local to the page and read-only to scripts. Check window and preload visibility, old references after update, brand checks, byte and item limits, replace and reset, and collection stress. Preserve shell independence.
- `web-identity-messages` Pass one bounded, typed navigator identity from browser to page, usable before commit and after load. Reject control bytes, invalid UTF-8, empty or oversized language lists, excess lengths, trailing bytes and wrong replies. Require a correlated acknowledgement. Keep the wire independent of HTTP header formatting. Share validation with the page identity constructor.
- `web-quad-messages` Connect the inspector’s element or text content quads and bounds to typed viewport queries. Translate the retained page geometry by the same scroll offset as input. Keep CSSOM and ordinary box replies independent, reuse sealed rectangle lists and their count limits and verify empty, wrapped, scrolled, fragmented and invalid nodes.

- `web-arena-usage` Expose a read-only allocated byte count for Runtime.getHeapUsage alongside the live charge. Count backing allocations once, including unused capacity in retained blocks and charged out-of-line storage. Distinguish these bytes from process RSS and the heap limit. Test sharing, growth, free slots, large allocations and collection with and without stress. Do not change allocation policy, roots or collection.
- `web-capture-messages` Request a full document frame at the current desktop layout width and height for Shadowdriver. Pass the expected content dimensions from a previous viewport reply. Validate the viewport and frame independently against the existing pixel limit. Reuse the sealed frame reply, check actual dimensions, direction, correlation and length. Reject inconsistent or excessive requests before painting.
- `web-capture` Capture the full content of a scale-one page in a bounded surface from the existing layout. Exclude classic scrollbars. Preserve the layout viewport and current offset, even after a failed capture. Check exact fits, overflow on either axis, clipping, text, cancellation, stale extents and the existing pixel cap. Compare the first capture against Hydrogen in fresh profiles. Keep normal scrolling independent of full capture.
- `web-window-scroll` Expose live window scrollX, scrollY, pageXOffset and pageYOffset from the same page-owned state used by paint and input. Verify global access, receiver, descriptors, replacement, clamping, multiple windows, closures and handler reads after a reveal. Avoid a second mutable copy of the offsets. Test the scroll event target and ordering separately from mouse events.
- `web-wheel-messages` Define a wheel input request with bounded viewport, finite CSS pixel coordinates and signed pixel deltas. Check numeric extremes, fractions, direction, length, request correlation and the corresponding acknowledgement. Keep the existing press and release state independent. Admit nested cookie messages during a wheel handler with the same validation as mouse handlers.
- `web-wheel` Dispatch a trusted wheel event at the current hit target with the observed desktop coordinates, deltas and cancellation behavior. Apply its default action to the shared viewport. Exercise both axes, subpixel input, boundaries, canceled events, window and document listeners, mutations, follow-up scroll observation, button state and subsequent clicks against Hydrogen. Keep unsupported combinations explicit.

- `web-node-identity` Separate document-local node identity from preorder. Assign a stable, non-recycled creation number in the live DOM, with the document first and the same 8192-node creation budget. Include it in a versioned sealed snapshot. Keep parent, selector and geometry indices local to a single snapshot. Validate key bounds, uniqueness, root identity, reordered keys, truncation, stale versions and exact byte limits. Test script edits and collection. Browser bindings must use these keys before structural mutations can ship.
- `web-cookie-messages` Support synchronous first-party document cookie reads and writes during a script turn. Use distinct nested operations and replies with parent operation ID and strictly increasing nonzero serials separate from parser fetches. Carry only bounded sealed UTF-8 cookie data (64 KiB per value), including empty strings. No URL, path, partition, headers or success bit revealing HttpOnly state. Distinguish denied and limit failures. Test direction, attachment size, permitted parent operation, mismatched or repeated replies and byte limits.
- `web-document-cookie` Install Document.cookie with a synchronous host hook in the current realm. No retained references to a host, unsafe code, global jar or page-supplied URL. The host supplies current text on each read and consumes one coerced string on a write. Use SecurityError for denied origins. Test brands, exceptions and nested reads during coercion, duplicate calls, empty values, loss of the host, bounded work and collection stress in both loading and live documents.
- `web-flow-elements` Support ordinary unknown HTML elements in normal flow, including explicit block and none, and the inline initial display. Preserve the distinct UA defaults and explicit limits of special elements and unsupported formatting contexts. Verify selector styling, unstyled text, nested blocks, margin collapsing and the css-box margin-trim references with item and container elements. Use the same layout and geometry for arbitrary tag names.
- `web-intrinsic-width` Implement min-content and max-content width in supported normal flow with bounded bottom-up contributions. Use the existing font measurements, break opportunities and box sizing, with nested block edges, margins, min/max constraints and no repeated subtree reflow. Keep cyclic percentages and unimplemented formatting contexts explicit. Verify the css-box margin-trim references and fresh Hydrogen controls for whitespace, ligatures, fixed descendants, borders and narrow viewports.
- `web-selector-errors` Keep invalid selector syntax distinct from recognized but unimplemented syntax, work exhaustion and interruption. Invalid selectors throw the realm's SyntaxError DOMException (12) in selector methods. Drop invalid stylesheet selector lists and individual invalid forgiving-list alternatives according to the grammar. Never infer a category from an error string. Check explicit CDP query failure, DOM brands and coercion, malformed groups and valid unsupported features.
- `web-table-markup` Parse ordinary HTML tables including caption, colgroup, table sections, rows and cells with implied tbody, tr, row and cell ends. Keep unsupported foster parenting, misplaced nodes and unhandled insertion modes explicit and bounded. Preserve parser script checkpoints, select and form state. Require a current open element in select scope as an internal invariant. Test implied options, nested scopes, valid and malformed tables, limits, and DOM serialization against fresh Hydrogen profiles.

- `script-completion` Repair the script completion value observed by Page::evaluate, without changing the host to guess or rewrite the input. Follow [StatementList evaluation](https://tc39.es/ecma262/multipage/ecmascript-language-statements-and-declarations.html#sec-block-runtime-semantics-evaluation) and ScriptEvaluation. In two fresh Hydrogen profiles `var a=42` returned undefined, `4; var b=3` returned 4 and `10; if(false){5;}` returned undefined. Vanadium exposed 42, 3 and false. Preserve empty versus undefined, nested lists, branch and loop completions, abrupt exits, try and finally, function returns and a retained object through collection. Test real page evaluations and the shared engine. Keep the gate for the builtin pilot closed.
- `web-address-messages` Carry the browser's serialized document URL before commit in a bounded sealed UTF-8 attachment. Define the typed request and acknowledgement. Check direction, tag, identity, byte length, UTF-8, controls, empty and oversized input, optional fragment and attachment confusion. Keep the parser path and request authority separate from script-visible address text.
- `web-document-address` Expose the browser's committed address through window.location.href, document.location, URL and documentURI from the first script. Cover stable object identity, string conversion, fragment and query, redirects, two pages, brand errors, hostile assignments and collection. Address writes remain explicitly unsupported until the browser handles navigation. Never use a script-visible field as proof of origin.
- `web-node-handles` Use stable traced handles for wrappers and static NodeLists. Resolve the current preorder only on traversal. Preserve the original event path through dispatch and the original pressed element through release. Never leave an untraced heap address in the input state. Exercise retained references and listeners after collection, two realms, a new parser checkpoint and stale or invalid handles. Keep structural edits private.
- `web-reorder` Support moving an existing closed subtree before a sibling or to the end of a parent within one complete document. Rebuild affected preorder, parent, child and end indices without changing keys or wrappers. Validate ancestry, reference membership and document constraints before mutation. Preserve the original tree on cancellation and allocation failure. Exercise forward, backward and deep moves, no-op, limits, serialization, live lists and GC stress. Keep parser insertions on their existing path.
- `web-move-child` Expose appendChild and insertBefore for connected nodes in completed documents. Match return values and hierarchy errors. Reject unsupported moves before side effects. Check ancestor moves, listener mutations during dispatch, press and release across edits, static against live lists, selectors, snapshots, geometry, scroll and pixels. Exercise retained references after collection. Hydrogen delivers a click after a sibling moves but suppresses it when the pressed element or one of its ancestors is removed and reinserted, even for `parent.insertBefore(child, child)`. Check both mousedown and mouseup listeners, as well as rejected moves. Preserve mouseup delivery.
- `web-html-metadata` Recognize UTF-8 encoding labels including utf8 in metadata, using the Encoding Standard's ASCII whitespace and case rules. Cover charset and pragma declarations, precedence, duplicate attributes and serialization. Keep CSP, refresh and unsupported encodings explicit. Exercise the grid-lanes reference pages that currently stop at the first meta element.
- `web-color-mix` Support bounded CSS color-mix with sRGB interpolation, normalized percentages, alpha premultiplication, transparent inputs, nested colors and currentColor resolved at the correct cascade stage. Test valid, invalid and unsupported spaces, depth and work limits and relevant CSS Color references. Preserve valid unsupported forms explicitly. Require a positive @supports result for a supported sRGB mix and maintain a negative or unsupported control for invalid or unimplemented variants.

- `web-host-invariants` Use a nonzero type for internally allocated document keys through snapshot production. Preserve recoverable errors on wire input and on actual exhaustion. Do not report an impossible zero key as a page limit. Keep validated language counts distinct from packet limits at serialization. Exercise the last supported key, exhaustion and the language count boundary. Preserve identity errors at the host boundary without duplicating messages.
- `web-foster-parenting` Implement the HTML tree builder's foster parenting rules for table text and elements, including pending table characters and whitespace. Preserve text coalescence, implicit row groups and bounded parser checkpoints. Compare against Hydrogen on text before, between and after cells, mixed whitespace, nested and malformed tables. Use the insertion primitive to keep an observed table's identity across scripts. Verify that a reference to the table survives insertion and forced collection.
- `web-dom-changes` Record ordered successful attribute, character-data and connected subtree mutations for the inspector by document key. Include removal and reinsertion at the same position. Keep enough information to replay each move against the preceding snapshot, including the destination and sibling relation. Enable observation on demand and bound its queue and retained bytes. After overflow require a new snapshot. Never delay or alter a script mutation on the observer's account. Include edits from event handlers and jobs. Unobserved pages pay no copying cost. Test idempotent assignments, repeated writes in one script turn, rejected writes and two documents. Include moves into expanded and unexpanded branches and a move followed by another edit on the same key.
- `web-dom-change-messages` Enable, reset and drain bounded ordered DOM change records. Use sealed data and stable document keys. Check discriminants, correlation, lengths, UTF-8, total size and overflow. Preserve observation across each script turn, including intermediate moves and repeated edits on one key. Limit pages to one outstanding observation stream per document. The browser must invalidate stale bindings on overflow before serving further commands. The first consumer is live DOM inspection, including text that enters and leaves a whitespace-filtered view. Two fresh Hydrogen profiles kept the backend key and replaced the frontend ID when hidden text reappeared or a node moved, even on appending the last child again.

- `web-value-messages` Serve the structured return value required by Shadowdriver's tab readiness probe. Add ToPage::EvaluateByValue { id, bytes } accepting the same script as Evaluate. It admits cookie exchanges, primitive results, throws and failures, plus FromPage::ByValue { id, bytes } with a sealed data attachment or FromPage::ValueError { id, reason } where ValueFailure distinguishes Chain, Unsupported and Internal. The original Evaluate must reject both new replies. Define an inert InspectorValue tree with Null, Boolean(bool), Number(f64), String(Vec<u16>), Array(Vec<Self>) and Object(Vec<(Vec<u16>, Self)>). No raw JSON or addresses. Expose encode_value(&InspectorValue) -> Result<Vec<u8>, Error> and decode_value(&[u8]) -> Result<InspectorValue, Error>, and limits MAX_VALUE_DEPTH 64, MAX_VALUE_NODES 16384 and MAX_VALUE_BYTES 1 MiB. Require an object or array root. Bound counts, depth and bytes before allocation, retain insertion order and lone surrogates, reject duplicate names, non-finite numbers, unknown tags, trailing data and invalid sizes. Exercise exact limits and wrong parent requests. Keep remote object handles separate.
- `web-inspector-result` Copy a live evaluated object or array into the by-value representation for a browser client using the current realm and existing object operations. Preserve enumerable own string keys, key order, getter calls, inherited array entries and holes. Never invoke toJSON. Duplicate shared subtrees, bound cycles and all allocations and honor cancellation and leases during re-entry and collection. In fresh Hydrogen profiles undefined object values were omitted, array holes and undefined, NaN and infinities became null, negative zero became zero. Enumerable symbol keys were skipped. Nested BigInt or symbol values could not be returned. A throwing getter gave an internal error. Check the pinned Shadowdriver tab readiness script, an object with null prototype, own __proto__, repeated children, malformed UTF-16 and near-limit inputs. Preserve the original result and exceptions for every primitive. Provide Page::inspect_value(value: js_engine::Value) -> Result<web_protocol::InspectorValue, web_protocol::ValueFailure> for object results only. Never resubmit the source string. Preserve stop and cookie failures for the caller.
- `web-color-precision` Defer rounding a computed color until the paint boundary, including inheritance for inline and block styles. Two Hydrogen profiles give rgb(191 32 0) with a green parent and color-mix(in srgb,currentColor,red) on both color and background. The same result is required when the background mix is on a child or the second mix paints the border. Check direct color(srgb .5 .25 0), alpha, nested mixes, paint, inheritance and bounds. Retain the byte pixel and display list contracts.
- `web-bigint-result` Support the primitive BigInt results required by Runtime.evaluate. Add Primitive::BigInt { bytes: u32 } for one bounded sealed ASCII attachment of decimal digits with optional leading minus. Validate canonical spelling, sign, length and bytes. Expose safe decoding to the host. Test zero, both signs, a number larger than a double, wrong parent, malformed strings, limits, thrown and returned values. Keep nested BigInts out of the by-value tree.
- `web-cookie-failures` Preserve the distinction between a failed cookie transport and a failed script at the typed page boundary. Scripts::turn currently erases CookieError::Internal into Error::Failed(message), including initial loads that return no live Page. Provide a dedicated Error::CookieHost instead. Keep Error::Limit separate, access denial a catchable SecurityError, and the existing evaluation and cancellation contract. Avoid a second diagnostic source. Check failure during initial scripts, a callback and input, and that the next turn works. Manganese maps CookieHost to Failure::Internal.

- `web-storage-messages` Provide typed synchronous localStorage operations within the same host script turns as document cookies. FromPage::LocalStorage { id, serial, request: StorageRequest } names no origin, profile, path or tab. StorageRequest has Length, Key { index: u32 }, Get { key_bytes: u32 }, Set { key_bytes: u32, value_bytes: u32 }, Remove { key_bytes: u32 } and Clear. For key or value bytes require one sealed UTF-16LE attachment, even if empty. Preserve lone surrogates. ToPage::StorageResult { id, serial, result: StorageResult } accepts Length(u32), Text { bytes: u32 } with the same encoding, Missing, Done, Denied, Quota, Limit or Internal. Provide MAX_STORAGE_BYTES of 10 MiB, MAX_STORAGE_KEYS of 16384, validate_storage(parent, expected_serial) and validate_storage_reply(pending) like the cookie pair. Check all lengths and their sums before allocation. Reject odd bytes, unsolicited replies, wrong operations, stale serials and Quota on non-writes. Test zero-length and exact-limit transfers, oversized replies and wrong parents. Share only the parent predicate with cookies. Reuse Utf16::Storage for the storage attachment limit. Document the host responsibilities.
- `web-local-storage` Expose a stable per-window Storage object backed by optional synchronous hooks on Host. Implement the localStorage getter, length, key, getItem, setItem, removeItem and clear with branded receivers, mandatory arguments and Web IDL conversions, preserving lone surrogates. Use the Length operation to enforce the getter's origin access check. The host selects the origin and computes key order. Test a second page sharing storage, page replacement, different origins, empty keys, reentry during conversion, an aborted turn followed by a fresh one and collection across calls. Denied is a catchable SecurityError (18). An over-quota setItem throws QuotaExceededError (22) with the old value intact. A 5242879-unit value and one-unit key fit. Another unit exceeds the limit. Keep transport limits and host errors distinct and uncatchable during load, input and callbacks. Use the page's existing DOMException and cookie failure contracts. Keep named properties and storage events for their own tests.
- `web-scroll-invalidation` Avoid a full relayout just to deliver wheel and scroll events. Invalidate a cached frame on actual document changes even when a listener or a getter throws. Track changes at the document mutation sites, account for layout input and document replacement, and keep the existing explicit invalidation for any untracked change. Exercise fractional wheel and repeated reads on a long menu with a counting Font. Prove no extra shaping on read-only turns and fresh geometry after changes to attributes, text and viewport. Preserve event dispatch, cancellation and capture semantics.

- `web-wheel-document` Dispatch trusted wheel events on a document installed without a Window. Consult a Window's blocking listeners only if the document has one, as for ordinary events. Exercise both passive and active listeners, document capture, cancellation, one default action, a thrown listener and forced collection using the standalone install path. Check the existing Page behavior too. Use accurate invalid-target errors.
- `web-parser-scopes` Keep malformed table and select input on fallible parser paths even if an open-element entry has unexpected data. Use the same checked errors as neighboring scope walks and exercise invalid scope lookups directly. Retain the malformed-input, nested scope and parser-checkpoint tests.
- `web-parser-insertion` Allow insertion before an open table without invalidating its stable key, wrappers or insertion point. Expose the same side-effect-free move validation for bindings before they decide which HTML effects they support. Preserve error order for no-op moves and recheck when committing. Exercise a table an earlier script observed, intervening text and elements, a second checkpoint after insertion, resumed cell parsing, nested scopes and collection. Reuse the checked subtree ordering and avoid stale preorder positions in parser state. Preserve parent links and ranges. Enforce existing allocation and cancellation limits. Check rejection of invalid anchors and interrupted edits without publishing a partial tree.

- `web-inspector-storage` Stop result inspection on a retained storage host failure just as for cookie failures. Cover failed access before traversal, in a getter and during the final job checkpoint. A failed getter must prevent later getters and queued jobs from running during the copy. Preserve the first host failure and any runtime stop for the caller. Check the public failure contract, catchable quota or access errors, a successful getter and forced collection.
- `web-active-formatting` Keep the HTML list of active formatting elements across tokens. Reconstruct entries after implied ends and misnested inline end tags. Handle markers, clearing to the last marker, duplicate entries, attribute copies and the adoption agency path with no furthest block. Compare balanced and misnested b, i, a and em, table cells and paragraph breaks with Hydrogen and the pinned parser fixtures. Inspect the two i elements in the local active-formatting case. Keep a distinct explicit stop where restructuring a block still needs reparenting. Preserve bounded work, stable identities and parser checkpoints.
- `web-formatting-adoption` Use the checked subtree operations for the remaining adoption agency path. Cover formatting around paragraphs, nested anchors, the bookmark, reconstruction after the loop, table foster parenting, attributes and the algorithm's iteration bounds. Compare DOM shape with the pinned HTML tree cases and isolated Hydrogen pages. Preserve wrappers exposed at a script checkpoint and keep malformed input and exhaustion fallible.

- `web-host-job-failure` A microtask queued before a fatal storage failure ran under the next browser command. Close that hole for cookie and storage host failures. Keep resumable runtime stops and ordinary exceptions unchanged. Discard pending work from the aborted host turn without invoking it, at an outer page boundary after calls unwind. Preserve unrelated pending jobs, the first host failure, cancellation and a usable context. Keep the queue cursor and traced captures correct. Check evaluation, getters, callbacks, a failure within the queue, pre-existing work, reentrancy, recovery and forced collection. Cover both stores. The original jobs_survive_uncatchable_stops test must pass unchanged.

- `web-css-comments` Preserve CSS token boundaries across comments. Match `p/**/.box` as one compound selector, keep genuine descendant spaces and handle adjacent comments. Never join `r/**/ed`, `wid/**/th`, `1e/**/+2`, `+/**/3px` or `[x~/**/=a]` into a different token or operator. Check the cascade and selector APIs against the same rules, including quoted text, escapes, error recovery and resource limits. Keep an explicit unsupported result where the original tokens cannot yet be represented.
- `web-html-trailing` Reprocess non-whitespace tokens after the body and after the document element in the correct insertion mode. Preserve comment parents, whitespace, implied elements, scripts and stable handles. Check malformed trailing content, duplicate end tags, EOF, nested formatting and the margin-trim reference `block-container-block-start-self-collapsing-item-has-larger-block-end-ref.html`. No new document or reset of the parser budget.
- `web-world-wrappers` Bind an additional realm to an existing live document. Give each world its own window, document, prototypes and node wrappers, with the page on the node and other worlds using the heap's weak table. Share the traced nodes, readiness, location, cookie hooks and document mutation limits. Test two extra realms, expando and prototype isolation, node identity after moves, lists, failed installation and forced collection. Event dispatch must never expose another world's wrappers or call a listener under the wrong global. Keep the default installation path and reject accidental duplicate installs.
- `web-world-messages` Add typed commands for creating a browser-selected isolated world and evaluating UTF-16 in that world, including by-value results. Use a bounded document-local slot distinct from the default and at most 32 isolated worlds per document. The browser owns names, execution context IDs and authority. Preserve the existing request and response checks, including storage, cookies, cancellation and asynchronous work. Test invalid slots, wrong replies, extra attachments, truncation, length limits and round trips. No additional privileges.
- `web-isolated-worlds` Create and evaluate in a bounded set of isolated realms on a live page. Retain each world for the document lifetime. Validate slots and reject unknown, duplicate and stale requests without falling back to the page. Share layout, scroll, identity, cookie and storage authority. Keep globals, exceptions, callbacks and asynchronous work in their originating realm and respect existing host failure rules. Exercise changed DOM and pixels across realms, microtasks, collection, cancellation, navigation and the limit. Keep page-only behavior unchanged.

- `web-parser-resources` Keep the blocking stylesheet cursor correct when new nodes precede a published table. Process each new sheet once in order and before the next script. Use stable creation keys across parser checkpoints, avoiding quadratic scans on ordinary append-only scripts. Three nodes inserted before `<table><td><link rel=stylesheet href=a.css><script>1</script>` can shift the link past the saved preorder. Reproduce that with a retained table, verify request count and budget, check the final flush and a subsequent link, and preserve pending cancellation from an interrupted parser insertion as an interrupted page load. Exercise a clean load on the same context after failure.

- `web-css-comment-declarations` Consume CSS comment boundaries in declaration lists and inline styles. Keep adjacent valid declarations when split property names, keywords, dimensions or signs are invalid. Apply the same syntax to @supports. Do not silently drop a valid feature the engine does not implement. Check recovery after malformed input and a style mutation, including selector and quoted value controls.

### JavaScript performance

At `83dccdd` only the two RegExp scripts completed on every run of the 217-script screen. This says little about general speed. Non-sticky misses with alternatives that share a prefix are expensive. The interpreter retries every branch at each position. Investigate skipping impossible starts and factoring literal prefixes when extending the regexp engine. Repeat the screen at H4.

### Compiler qualification

Keep the [execution contract](architecture.md#execution-tiers) as units
land. The comparisons below are conditional on correctness and the
browser's P4 measurements. Only two of the first 217 benchmark scripts
ran reliably. That screen cannot choose a compiler.

1. **Attribute the cost.** Separate startup, parsing, interpreter work,
   builtins, allocation and collection pauses, layout, paint and I/O on
   recorded pages and working applications. Compare the same computation
   against JSC or Bun and Wasm against V8. Report results, executable
   identity, peak and retained memory, cold and warm time and dispersion.
   Include Speedometer and JetStream when their cases run correctly.
   Treat a failed workload as missing coverage. No percentage target has
   been qualified.
2. **Qualify code generation offline first.** If execution dominates,
   evaluate the existing Forge x86-64 path on a small function with a
   runtime call, an exceptional edge and a live root. Compare a template
   baseline with direct optimizing compilation. Test compilation latency,
   code size and time to recover the compilation cost. Check relocations,
   calling convention, safepoint coverage and frame reconstruction before
   considering executable code in a browser. A successful Rust build does
   not establish these properties.
3. **Prove each tier.** With independent review and the owner's executable
   memory decision, compare forced interpreter, forced baseline, forced
   optimizing and mixed calls. Exercise cold entry, invalidation, forced
   collection, deoptimization, exceptions, cancellation and exhaustion.
   Compare case IDs, return values, throws, side effects and job order
   against the interpreter on the same frozen suites. Record actual tier
   entry and fallbacks separately. A fallback cannot count as compiled
   coverage. Keep only tiers that improve representative journeys after
   including compilation, collection, memory and startup costs.

**Evidence behind the design.** [JavaScriptCore](https://docs.webkit.org/Deep%20Dive/JSC/JavaScriptCore.html)
collects feedback in LLInt and its baseline JIT. DFG speculates and
[FTL uses B3](https://webkit.org/blog/5852/introducing-the-b3-jit-compiler/).
[Bun's experimental AOT compiler](https://bun.com/bun-aot-how) reuses
JavaScriptCore's runtime and values with its own machine backend. An
offline whole program does not have the latency constraints of scripts
arriving during navigation. [v8-blood](https://github.com/yvescomputer/v8-blood/blob/main/docs/ARCHITECTURE.md)
uses one optimizing path from bytecode and feedback. That is a reason to
test skipping the baseline tier.

[Forge at fdb68c3](https://github.com/laputa-systems/forge/blob/fdb68c3cf146ad3fd5dde4051ee236cb76468420/crates/forge-codegen/src/isa.rs)
is the first backend to evaluate. Its per-function result includes code,
alignment, relocations, unwind data and source lines. It has register
allocation and x86-64 instruction selection. A line table is insufficient
for roots and deoptimization. Verify that this Rust-oriented backend can
describe live references, exit state, helper calls and traps before
adopting any component. Keep Forge as the browser's build tool a separate
decision from using it in an engine.

### H3: the core

Expert units, one agent each, at most four at a time:

1. `heap`, `numbers` and `regexp-engine`, side by side.
2. `parser`, after `numbers`.
3. `runtime`, after all three. It includes every type in `src/types/`, because workers may not write there.
4. `core`, after `runtime` and `parser`. It must run test262's own helper files, because every other case needs them. It also creates the files and tables that all later units fill in; Node can list the names, lengths and attributes. It may change `js-runtime`, and later units may not.

Requirements beyond the units' own acceptance:

- **First script early.** Get `print(1 + 2)` through all layers before any layer is complete. Then a function call, then an exception.
- **Heap review.** Stack scanning in optimized Rust is a question of memory safety, not only of correctness. Before H4, a second expert who did not write it reads all of `js-heap` and tries to break its safe interface. Each item below gets a test in debug and optimized builds, with LLVM and with Forge, because each places values differently. (An early Forge miscompiled copies between overlapping `Cell`s, which this heap is full of. Its roadmap says that is fixed.) The tests of the stack scan must fail when it is off:
  - a container held only by a local variable; a pointer to the end of a cell; a value kept as `f64`; references in the frame of the caller of `Context::new`
  - characters borrowed while allocating, and allocation during a callback that re-enters the same object
  - a freed cell whose place is used again by another type
  - weak references, table entries whose value refers to the key, and cleanup after collection
  - references held after the `Context` was dropped

  If the scan misses a case, add an explicit scoped root there and state the rule in the contract. If that is not enough, stop and correct the contract before any worker starts.
- **Stress.** At `7e83eb8`, the 222 harness cases took 1.47 s normally and 465.61 s with collection at each allocation in a shared-host screen. Results matched. The collector improvement at `f2ebc2b` reduced the CPU cost of a single stressed assertion about fivefold. Run a sample before accepting a unit. The first, middle and last passing cases in suite order are repeated, preferring positive cases. Use `climb run --gc-stress` for a wider check.
- **Speed.** With four processors on Threadripper, strict Forge at `afd5b4e` took 0.48 s from a builtin edit to the case result, 0.83 s after a runtime edit and 46.15 s for a warm core unit including stress. Stock rustc at `79526fe` took 0.57, 2.00 and 50.37 s. Both met the [build limits](#build-loop). On the same revision (`afd5b4e`) five alternating pairs gave median Forge to stock CPU ratios of 0.70 for the builtin and 0.37 for the runtime.

H3 is done when `make next` offers the 12 pilot units and the build limits hold.

### H4: the pilot

The 12 units were chosen before any code exists, to cover different ways to fail: `math`, `uri` and `json` (plain), `number`, `date` and `string` (exact algorithms), `array` and `proxy` (order of observable steps), `collections` and `array-buffer` (heap), `promise` (jobs), `errors` (messages and stacks). Do not exchange them later.

### Speed

Measure from H3 on, but only to notice a wrong design early. Nothing waits for these numbers, and no unit is judged by them.

- **Scripts:** the shell suites of Ladybird's [js-benchmarks](https://github.com/LadybirdBrowser/js-benchmarks), such as SunSpider, Kraken, Octane, GarBench and AsyncBench. The repository states no licence, so pin and fetch it like the other sources and never commit its files.
- **Reference:** Node with `--jitless`, which is V8's interpreter alone, and Node as it is. Use the pinned LibJS runner from E1 when the invocation is comparable.
- **When:** at the end of H3, H4, H5 and H6. Write time, peak memory, processors, load of the host and spread of repeated runs into the commit message, and the conclusion here.
- **Look into it** when a suite takes more than three times as long as `--jitless`. That number is a first guess.

## Build loop

- **Layout.** Crates without a heap come first: numbers, regexp, parser. Then one small, stable runtime crate. Then the interpreter and one crate per builtin family. A builtin edit must not rebuild the runtime.
- **Profile.** Cargo's executable tests install test-profile shells at the development paths. Keep the unoptimized collector checks, then run the development build last. Grade that build on every lane.
- **Page tests.** With cargo-nextest installed, add `PAGE_RUNNER=nextest` to `make check`, `make unit` or `make land`. This distributes the independent page tests over the admitted CPU slots. No retry, filter or extra optimization is used. Cargo still runs the rest of the workspace and the page documentation tests. The development build remains last. Leave the variable unset for Cargo's usual per-binary runs. At `97c213e` strict Forge and cargo-nextest 0.9.146 listed the same 196 tests as `forge test -p web-page --tests -- --list`.
- **Lanes.** Each lane keeps its own target directory, and nothing shares a live one. kache serves dependencies and unchanged crates across lanes. Reuse lanes: the campaign host's disk is ext4, so a new worktree cannot clone a warm target.
- **Admission.** On the campaign host, builds and test runs go through `cpu-slot` and `agent-admit`. Its agents share 24 processors and 32 GB, so plan for 4 to 6 lanes of 4 processors and 4 to 5 GB.
- **Compiler.** Use strict Forge for incremental development and keep stock `make check` as the control. The shipping compiler still needs qualification.
- **Limits, to be corrected by the first measurement.** 5 s from a builtin edit to a rerun failing case, 15 s after a runtime edit, 60 s for `make unit`. If one change of layout does not reach them, stop for the owner.

### Development with Forge on Threadripper

Use the x86-64 musl archive in the [Forge tools lock](https://github.com/laputa-systems/forge/blob/2487a25633e59a2ab85e97f720903eb70f05f9e7/.github/tools.lock.json) for release `a64817340a324123b77c432f0c6c04350fe098a2`. Verify the archive against that lock and unpack it under `.work/tmp/forge` in the primary checkout. From any lane, set up the matching compiler and disable fallback. Replace `check` with the desired make target.

    export TMPDIR="$PWD/.work/tmp"
    mkdir -p "$TMPDIR"
    root=$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")
    forge_root="$root/.work/tmp/forge/forge-0.2.4.nightly20261109-x86_64-unknown-linux-musl"
    export PATH="$forge_root/bin:$PATH" FORGE_HOME="$root/.work/tmp/forge/home"
    export FORGE_BACKEND="$forge_root/lib/librustc_codegen_forge.so"
    export FORGE_NO_LLVM_FALLBACK=1
    export RUSTUP_TOOLCHAIN=nightly-2026-11-09-x86_64-unknown-linux-musl
    FORGE_RUSTC=$(rustup which rustc) && FORGE_CARGO=$(rustup which cargo)
    export FORGE_RUSTC FORGE_CARGO
    agent-admit --memory-max 2G --wait 10m -- cpu-slot run --cpus 4 -- \
        sh -ec 'export CARGO_BUILD_JOBS=$CPU_SLOT_COUNT CARGO_NET_OFFLINE=true
                exec make CARGO=forge check'

## Scope of test262

Of the pinned suite, 93,004 cases in 48,427 tests are admitted. The rest is left out for these reasons, with counts in `conformance/suite.tsv`: V8 itself fails, skips or is unsteady; V8 has not shipped the feature; the test needs threads with shared memory; or it covers Intl, which waits for H6.

## Evidence for the harness

- `tools/climb/tests/harness.rs` runs engines that cheat: always success, always SyntaxError, recognising a path, reading a test's metadata, answering only negative tests. It also covers hangs, crashes, early exits, edited suites, edited tables, and units that stray or are unfinished. All are caught.
- Node 26.14.0 behind `tools/climb/tests/node-shell.mjs` passed all 1,045 cases of `built-ins/Map`, `built-ins/Promise/all`, `language/statements/for-in`, `harness` and `annexB/language/literals` on 2026-12-25. After the harness began to hide metadata, it passed 659 of 660 cases of `harness`, `language/comments`, `built-ins/Map/groupBy` and `built-ins/Function/prototype/toString`; the other is a module, which the adapter does not support.
- On Threadripper (x86-64 Alpine), the full suite against Node took 4 min 23 s on 20 processors and 0.8 GB, on 2026-12-26: 91,278 of 93,004 cases passed. The adapter lacks modules (713 cases) and dynamic import (about 560 failures). Most of the other 450 failures are features newer than Node's V8 14.6, such as `Iterator.zip`. The rest were not looked at one by one.
- A historical file-level comparison matched 48,405 of the 48,427 admitted files to passes in [Ladybird's published results](https://github.com/LadybirdBrowser/libjs-data) of 2026-12-26, which use a newer test262. It cannot give a pass count for the 93,004 individual cases on the pinned build.

To grade Node yourself, put this in an executable file and pass it to `climb run --engine FILE`:

    #!/bin/sh
    exec node /path/to/tools/climb/tests/node-shell.mjs "$@"

## Known limits

- The harness does not limit an engine's memory. `--max-heap` does, and on Threadripper `agent-admit` limits the whole run.
- A test that imports files runs under its real path, with its metadata. Only the lint and the review stop an engine from recognising it.
- The harness is built for careless workers, not hostile ones: building and grading runs their code with your rights.
