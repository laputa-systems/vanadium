# Running a page

`wsh` is a headless embedder of `web-page`. It loads one local document,
prints one answer and exits. It has no browser, network or persistent
profile. A real browser will embed the same page code.

    wsh --root=DIR --document=PATH --dump=dom|layout|pixels|tests [--font=FILE]

Run `wsh -h` for examples or `wsh --version` for the build revision.
Make embeds the checkout revision. A direct Cargo build without
`VANADIUM_REVISION` identifies itself as unversioned. Use
`--document=-file.html` for a filename that starts with a dash.

The file loader requires x86-64 Linux with `/proc/self/fd`. It pins each
component before opening a regular file for reading. It allows 4,096
requests, at most 16 MiB each and 64 MiB altogether. The output limit
is 8 MiB. Discard the output on interruption or any nonzero exit.
The page library itself has no filesystem requirement.

For layout and pixels, `--font` supplies a regular file of at most
16 MiB. Only the operator selects this file. The document has no access
to that path. The shell opens the first face, with no fallback, and
uses it for shaping, geometry and masks. Omitting the flag keeps the
path for documents that need no text metrics.

On Ctrl-C (SIGINT), SIGTERM, SIGHUP or SIGQUIT the shell stops at the
next host checkpoint, drops any pending answer, reports interruption on
standard error and re-raises the signal. The parent receives signal death
(shell status 130 for Ctrl-C). A second signal takes its default action
immediately, including during a blocking read or write.

The document path is relative to the root. It names an HTML file. Treat
the root as one HTTP origin. Resolve relative and root-relative resources
there. The shell alone opens files. Refuse paths outside the tree,
including through symlinks, and report unavailable resources. The shell
does not take a user script, a second document or an expected answer.

In tests mode the host accepts form POSTs at the pinned WPT
[`echo-content-escaped.py`](https://github.com/web-platform-tests/wpt/blob/ce7ec4ba11aa2ceac6c330dbde92af3caa1494bc/FileAPI/file/resources/echo-content-escaped.py)
path. Pass the serialized body to `Host::submit_form`. The shell
returns escaped bytes as UTF-8 plain text for the destination document.
It never runs server code. A submission consumes one request. The
1 MiB body limit applies before escaping, and both the body and reply
count towards the 64 MiB page budget. Other destinations fail.

Use an 800 by 600 CSS pixel viewport at scale one. A successful process
writes only the selected result on standard output.

| Dump | Answer |
|---|---|
| `dom` | HTML serialization of the document in UTF-8 |
| `layout` | Boxes in tree order. One tab-separated line per box with node number, x, y, width and height in CSS pixels. Coordinates are relative to the viewport. |
| `pixels` | 800 × 600 straight RGBA pixels over white, four bytes per pixel, left to right from the top row |
| `tests` | The complete test report below |

Exit 0 after writing the answer, 1 for a load or evaluation failure, 2 for
invalid arguments, 3 for an unsupported feature. For exit 3 end standard
error with `wsh: unsupported NAME`. A partial result cannot count as a
success. Tests use ordinary pages, so an unfinished renderer must report
unsupported until it can handle the page. Do not guess the output.

## Test reports

Only in the tests mode, the shell serves a reporting script in place of
`/resources/testharnessreport.js`. It calls `setup({output: false})` to
avoid mutating the page under test. Use the completion callback to obtain
the harness status and the list of names and statuses. The page engine
knows nothing about the test library. A missing callback, a duplicate
name or an incomplete report is a failure.

Write one line per subtest, then one completion line. The fields
are separated by single tabs. Encode names as four lowercase hexadecimal
digits per UTF-16 code unit, including isolated surrogates. Use the
numeric testharness statuses unchanged. For example, one passing test
named `A` and a successful harness produce

    case	0	0041
    done	0

An individual failed assertion is a valid result. The grader compares
each name to the reference and requires a successful harness.

## Grading a page

On Threadripper, install the verified targets from the sibling Manganese
checkout. Follow `oracle/harness/wpt/README.md` there to set up the
Hydrogen store. Run isolated captures with `--target` for the script
tests and `--references --target` for the reference pairs. From the
primary Vanadium checkout, install both exports.

    export TMPDIR="$PWD/.work/tmp"
    for name in wpt wpt-ref; do
        cp "../manganese/.work/tmp/$name.tsv" "$TMPDIR/$name-import.tsv" &&
        test "$(git hash-object --no-filters "$TMPDIR/$name-import.tsv")" = "$(cat "conformance/$name.digest")" &&
        mv "$TMPDIR/$name-import.tsv" ".work/$name.tsv" || exit 1
    done

To grade reference pairs, also install Noto Sans Regular from the
Manganese font assets. Run these commands in the primary Vanadium
checkout on Threadripper. The Manganese build stages the assets.

    agent-admit --memory-max 2G --wait 10m -- cpu-slot run --cpus 2 -- make -C ../manganese native
    cp ../manganese/.work/tmp/font-match/assets/fonts/noto/NotoSans-Regular.ttf "$TMPDIR/wpt-font.ttf" &&
    test "$(git hash-object --no-filters "$TMPDIR/wpt-font.ttf")" = "$(cat conformance/wpt-font.digest)" &&
    mv "$TMPDIR/wpt-font.ttf" .work/wpt-font.ttf

Every checkout grades against these shared files. Each Git blob ID covers
the WPT commit, browser and report digests, every name or pair and its
grading basis. `make check` verifies installed targets. A checkout without
them can still work on JavaScript. Grading an area requires its target.

    agent-admit --memory-max 2G --wait 10m -- cpu-slot run --cpus 3 -- make web T=dom/nodes
    agent-admit --memory-max 2G --wait 10m -- cpu-slot run --cpus 3 -- make web T=css/css-display

Use one document path to isolate a failure. Omit `T` to run every area.
This diagnostic still exits unsuccessfully for incomplete coverage.
Its denominator, documents and pass rules are unchanged. Never interpret
an unsupported control as a run of failing browser algorithms.

The full run reports the fraction of applicable cases passing in each
[area](../conformance/web.tsv). Each area is a path and protocol.
Count how many pass every applicable case. Average the area fractions
with equal weight, so a large set of Range assertions cannot dwarf a
smaller feature. A control failure earns no passes for that protocol
and does not shrink the denominator. A partial run cannot give an
overall score. Neither a percentage nor an area score establishes
product readiness.

    agent-admit --memory-max 2G --wait 10m -- cpu-slot run --cpus 3 -- make contracts

This blocking run selects exact (protocol, document) pairs from the
[contract list](../conformance/web-contracts.tsv). It uses the same
verified targets, font, controls and case rules. A listed document
must have at least one Hydrogen or standard requirement. For scripted
pages all required assertions have to pass and even observation names
must match. A document can have different roles in the two protocols.
The grader gives the engine the document and resource tree. It keeps
the target separate. Each protocol starts with a temporary control page.
Failing that control invalidates all passes for its protocol.

An area unit must also pass every applicable case in its areas before
it can land. For release, verify all areas and the [landing ledger](coordinating.md)
and run every applicable case again.

    agent-admit --memory-max 2G --wait 10m -- cpu-slot run --cpus 3 -- make qualify-web

This fails if any area lacks a reviewed contract or has an open unit.
Every Hydrogen or standard row in the verified targets is applicable,
including rows outside the short contract list. Skip documents that
only contain observations at qualification. The full canary still
runs them. Preserve all names in a mixed document. No selection can
excuse a missing report, an unsupported feature or a failed control
for an applicable case. Run browser integration checks separately.

For `testharness`, the control has two fresh names. It expects one
correct pass and one correct assertion failure. Every document must
produce the exact set of names as UTF-16 code units, in any order.
Omitting an observation also invalidates the document.

For `reftest`, two control pages paint one and two pixels from the
top left in distinct fresh colors. The grader independently checks each
colored pixel and requires white everywhere else. Render each WPT
test and its reference in
separate invocations with `--dump=pixels` and the same verified
`--font` argument as the controls. Require 1,920,000 bytes per
answer and opaque alpha throughout. For `match` the two answers must be
identical. For `mismatch` they must differ. This compares two renderings
by the engine under test. The expected relation comes from WPT and
the decision to require it comes from Hydrogen or the standard.
There is no stored screenshot.

Both protocols require passes for `hydrogen` and `standard` and count
`observe` results separately. Each document still owes a valid answer.
Only status 3 with empty standard output reports unsupported work.
The [area table](../conformance/web.tsv) gives the current document and
case counts by protocol and owner.

## Ownership

For static pages, call `web_page::run` once on a fresh thread or create a
`js_engine::Context` before sandboxing and reuse it with `web_page::run_in`.
An answer borrows the page's data only during `Host::present`. Each call
parses a fresh document. A host must discard all output on failure.

The `web-shell` unit owns the command, resource boundary and page entry
point. Test them with a fixture page provider inside the tests. Keep file
I/O, command arguments, serialization of test reports and reporting
script injection in `wsh`. The `web-first-page` unit connects the real
document, style, layout and paint crates through `web-page`. It must
exercise the three rendering answers on the same input. The later web
units implement the [standards](architecture.md#the-dom-and-scripts)
in their own crates. Only the browser integration uses the interprocess
protocol.
