# Running a page

`wsh` is a headless embedder of `web-page`. It loads one local document,
prints one answer and exits. It has no browser, network or persistent
profile. A real browser will embed the same page code.

    wsh --root=DIR --document=PATH --dump=dom|layout|pixels|tests

Run `wsh -h` for examples or `wsh --version` for the build revision.
Make embeds the checkout revision. A direct Cargo build without
`VANADIUM_REVISION` identifies itself as unversioned. Use
`--document=-file.html` for a filename that starts with a dash.

The file loader requires x86-64 Linux with `/proc/self/fd`. It pins each
component before opening a regular file for reading. It allows 4,096
requests, at most 16 MiB each and 64 MiB altogether. The output limit
is 8 MiB. Discard the output on interruption or any nonzero exit.
The page library itself has no filesystem requirement.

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

On Threadripper, install the verified target from the sibling Manganese
checkout. Follow `oracle/harness/wpt/README.md` there to set up the
Hydrogen store and run the isolated capture with `--target`. From the
primary Vanadium checkout, install its output as follows.

    export TMPDIR="$PWD/.work/tmp"
    cp ../manganese/.work/tmp/wpt.tsv "$TMPDIR/wpt-import.tsv"
    test "$(git hash-object --no-filters "$TMPDIR/wpt-import.tsv")" = "$(cat conformance/wpt.digest)" &&
        mv "$TMPDIR/wpt-import.tsv" .work/wpt.tsv

Every checkout grades against this shared file. Its Git blob ID covers
the WPT commit, both reference digests, every name and its grading basis.
`make check` verifies an installed target. A checkout without it can
still work on JavaScript. Grading an area requires the target.

    agent-admit --memory-max 2G --wait 10m -- cpu-slot run --cpus 3 -- make web T=dom/nodes

Use one document path to isolate a failure. Omit `T` to run every area.
The grader first runs a temporary page with two fresh subtest names.
It must receive one correct pass and one correct assertion failure. A
shell that fails this control earns no credit. The grader gives the
engine the document and resource tree. It keeps the target separate.

Every document must produce the exact set of subtest names, in any
order. A missing observer also invalidates the document. Compare names
as UTF-16 code units. Require passes for both `hydrogen` and `standard`.
Count `observe` results separately. Any failure to meet these conditions
makes `make web` fail. The first target requires 10,847 passes in 289
documents. It covers DOM nodes and HTML parsing, with other areas still
to come.

## Ownership

The `web-shell` unit owns the command, resource boundary and page entry
point. Test them with a fixture page provider inside the tests. Keep file
I/O, command arguments, serialization of test reports and reporting
script injection in `wsh`. The `web-first-page` unit connects the real
document, style, layout and paint crates through `web-page`. It must
exercise the three rendering answers on the same input. The later web
units implement the [standards](architecture.md#the-dom-and-scripts)
in their own crates. Only the browser integration uses the interprocess
protocol.
