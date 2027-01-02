# Roadmap

## Status

**H3 met the build limits.** The owner accepted the [architecture contract](architecture.md). [E1](#engine-selection) selected the embedded Ladybird engine for integration; retain the independent engine as a control. Open work is in [typed tickets](../work/tickets/); the [pilot hold](../work/decisions/van-1-pilot-hold.json) remains in force.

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

Integration and host qualification work is tracked in [tickets](../work/tickets/).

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
only. See [VAN-51](../work/tickets/VAN-51.json) for child documents and the resource loader.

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
earn no credit. See [VAN-51](../work/tickets/VAN-51.json) for child frames and network images.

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

The first static page landed at `92b310a`. It parses HTML into cells, applies the cascade, lays out blocks and paints their backgrounds. In a comparison with two fresh Hydrogen profiles, all 23 DOM dumps and 22 supported layouts and pixel buffers agreed. The next full run (`5c8e927`) kept 28349 passes with 64655 unsupported, no failures, timeouts or crashes. At `0c01c2c` the live API exposes all five node kinds. All twelve background clipping fixtures matched layout, DOM and pixels with two fresh Hydrogen profiles. At `f1b98cb` all eight additional block-edge cases matched DOM, geometry and pixels in two fresh profiles. The Manganese font host on `30b82c0` matched ten full frames of text. At `ee5b2e8`, twelve viewport and font-relative length cases matched all 36 outputs in two profiles. At `480207a` documents and elements expose static selector lists and live child lists. The page host and `wsh` now use the same optional font adapter. The live page can report the four CSS rectangles of each visible block. At `4546852`, a full run passed the same 28349 cases as `abc3489` with no ordinary failures, timeouts or crashes. The shell matched Hydrogen on all ten original text frames and 20 more with nested inline content, split text and line breaks. At `a681c2d` the layout keeps individual inline fragments for pointer targeting and client rectangles. All 28 new pixel comparisons and 26 layouts matched Hydrogen. Two widths differed by 1/64 CSS pixel. At `fb4bce6` the host uses linear design advances before rounding to layout units. At `70fbd6a`, a full run kept the exact 28349 passes and 64655 unsupported case IDs from `4546852`, with no failures, timeouts or crashes. The page layout now measures overflow and classic scrollbars. At `78aefc0` the painter can scroll a document without changing layout. Vanadium matched 463 of 693 full frames across two fresh Hydrogen profiles. The remaining differences affect edges of short and clipped scrollbar thumbs. Manganese `a7755d15` uses the request state messages at `0e4f79d` to cancel stalled transfers. At `15aa6a6`, a full run kept all 28349 passing cases from `e5f5438` with the same 64655 unsupported cases and no failures, timeouts or crashes. At `ddff967` the live document and its sealed snapshot share stable node keys. Use them in browser and script bindings before exposing subtree moves. Exact wrapping, scrolling, text quads and fallback faces are covered by [web work tickets](../work/tickets/). See [static and live documents](#static-and-live-documents) for the identity contract.

Use checked cell leases as described in [Values](architecture.md#values). At `9501d68` the 24 heap tests and seven documentation examples passed on Threadripper in debug and release with both LLVM and strict Forge. In a disposable copy without the stack scan the same six tests failed in all four builds, including the caller frame, local list, one-past-end and tagged floating-point roots. The independent review still has to cover the current heap, including stack pruning, the borrowed-record queue and arena accounting added since the initial review. The original reviewer reproduced lost unaligned roots and unbounded weak reads before a provider stop interrupted review. Both have regressions. The [stack rule](architecture.md#heap) requires a lease for unaligned storage. Independent review is incomplete and remains required before H4.

Keep the heap fixed at the tested tree `2b9636edf6e8340ed999fa7eb9c2eaad4ddfd59b` until that review closes. `make check-heap` checks the committed tree and rejects local changes under `crates/js-heap`. It runs in `make check`. Remove the guard once the reviewer has signed off, or update the reviewed tree together with any required fixes and repeat the four builds. This is the tree at `9501d68` and `06771e6`. Include the changes since the interrupted review at `06b38c0`. Cover optimized stack scanning and caller roots on both compilers, leases and reentrant marking, weak reads and tables, arena reuse, teardown and outstanding leases. Preserve the existing regressions. Record independent findings and their resolution against this tree before claiming the four pilot lanes.

The numbers crate at `19d134a` supplies BigInt bitwise operations, shifts, exponentiation and exact mixed comparisons. The builtin units still need fixed and precision formatting and comparisons of platform power results with V8. RegExp currently reports unsupported for Unicode sets and properties, Unicode case folding, some Unicode capture identifiers, lookbehind and inline modifiers. See [VAN-56](../work/tickets/VAN-56.json); do not implement second versions in builtins.

The product, its scope and the reasons are in Manganese's roadmap, under "Campaign: native engine". This page covers the engine only.

## Resume

1. **Work on Threadripper,** not on the owner's Mac: `ssh josh@threadripper`, then `cd ~/repos/laputa-systems/vanadium`. The pinned sources are in place there and `make check` passes.
2. **Look at the host first.** Other projects share it. `uptime` showed a load of 4,300 one hour and 6 the next. `cpu-slot status` shows free processors.
3. **Run every build and suite inside both limits:**

       agent-admit --memory-max 4G --wait 5m -- cpu-slot run --cpus 4 -- make check

   All agents on the host share 24 processors and 32 GB. Set `TMPDIR` to `.work/tmp` of the checkout.
4. Read [Coordinating](coordinating.md) and the [tickets](../work/tickets/). Check holds and prerequisites before choosing work.

## Decisions

- The product is one static x86-64 executable, with Forge as compiler and Crabc as C library in the end. LLVM and static musl are the start. Manganese's roadmap has the conditions under "Shipping form". So `vsh` stays static, and only `js-heap` may ask the C library for anything unusual, such as where the stack starts.
- The engine replaces both V8 and Blink. It has no V8 C++ API.
- JavaScript follows V8 15.6.75.27, the version in the Hydrogen oracle. DOM, CSS and layout follow the standards. Check kept operations with native tests, page contracts and their actual clients. Keep the full web-platform-tests target for comparison.
- Interpreter first. Preserve the [execution contract](architecture.md#execution-tiers) for later tiers. Qualify a compiler only if measured sites need one.
- While there is no compiler, renderer processes may not map executable memory.
- The engine reaches the system only through its embedder. Between processes there is one typed protocol, and the browser side treats every message as hostile.

## Work

Execution work and prerequisites are in [tickets](../work/tickets/). The
[cutover mapping](typed-work-migration.md) relates the old grading units to
tickets. The grading tables and landed cases remain conformance evidence.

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

The static interpreter, confined page, selected collector review and runtime
qualification are tracked in [VAN-46](../work/tickets/VAN-46.json),
[VAN-47](../work/tickets/VAN-47.json) and [VAN-48](../work/tickets/VAN-48.json).
Keep the H2 control, ledgers and shipping requirements intact. No dynamic
libraries, extra C++ components, executable mappings or second runtime are
approved for the product. The independent implementation has its own
[heap review](../work/tickets/VAN-45.json) and pilot hold.

### Web qualification

The [contract list](../conformance/web-contracts.tsv) protects the five
CSS background, five CSS Box and 168 CSS Color passes above. `make contracts`
runs them with the original controls. The full target stays pinned.
Of its 177296 requirements, 173804 depend on the upstream script harness.
Range and Selection alone account for 78445. A count of assertions
does not measure completed operations. Follow the
[coordinator rules](coordinating.md#tables-in-conformance) to extend
the list. The first areas still need coverage beyond these regressions.
The other 27 areas do not yet have a contract; see [VAN-49](../work/tickets/VAN-49.json).

### Static and live documents

A document assigns creation numbers once. Preorder positions identify nodes
only within one snapshot. Preserve stable identity across structural edits,
collection and browser bindings. Schedule applicable area and implementation
work from [tickets](../work/tickets/); the retained
[area table](../conformance/web.tsv) assigns test data, not work priority.

### Compiler qualification

[Measurements and offline compiler qualification](../work/tickets/VAN-53.json)
must precede any tier selection. Executable memory is not approved; the
[owner hold](../work/decisions/van-54-executable-memory.json) applies to
[VAN-54](../work/tickets/VAN-54.json).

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

### Independent runtime

The collector guard remains in force until the independent
[review](../work/tickets/VAN-45.json). The original 12-unit pilot remains
[parked](../work/decisions/van-1-pilot-hold.json). Its acceptance requires
8 of 12 units landed, no lost landed case, no coordinator edits of worker
code, and review finding no gamed result. After a second pilot failure,
stop for the owner.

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
