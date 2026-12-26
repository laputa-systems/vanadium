# Roadmap

## Status

**2026-12-25: the harness is done (H1). Nothing after it is authorized.** The next step is H2, the architecture contract, and it stops for the owner. No heavy build has run.

The product, its scope and the reasons are in Manganese's roadmap, under "Campaign: native engine". This page covers the engine only.

## Decisions

- The engine replaces both V8 and Blink. It has no V8 C++ API.
- JavaScript follows V8 15.6.75.27, the version in the Hydrogen oracle. DOM, CSS and layout will follow the standards, graded by the web-platform-tests that Hydrogen passes.
- Interpreter only. A compiler is considered when measured sites need one.
- While there is no compiler, renderer processes may not map executable memory.
- The engine reaches the system only through its embedder. Between processes there is one typed protocol, and the browser side treats every message as hostile.

## Steps

| Step | Result | Stops for owner |
|---|---|---|
| H1 | Harness, pinned sources, tables and controls | done |
| H2 | Architecture contract: values, heap, rooting, exceptions, builtin calls, crate borders, the embedder interface and the process protocol. Reviewed by a second strong agent. Fixes the file paths in `units.tsv`, which are provisional until then | Yes |
| H3 | Strong agents land `numbers`, `parser`, `runtime`, `regexp-engine` and `core`. Measure the build loop and correct the crate layout. Needs a quiet host | |
| H4 | Dry run of the worker loop, then a pilot with four worker lanes on 12 builtin units | Yes |
| H5 | Every admitted test262 case; add V8's mjsunit as a second suite | At milestones |
| H6 | Intl for en-US, then Wasm | |

The pilot passes when 8 of 12 units land, no landed case is later lost, the coordinator edits no worker code and review finds no gamed result. Otherwise fix the briefs or the crate borders and repeat once. A second failure means stronger workers or a stop.

DOM, CSS and layout get their own steps and their own suite after H2 fixes the crate borders.

## Build loop

- **Layout.** Crates without a heap come first: numbers, regexp, parser. Then one small, stable runtime crate. Then the interpreter and one crate per builtin family. A builtin edit must not rebuild the runtime.
- **Lanes.** Each lane keeps its own target directory, and nothing shares a live one. kache serves dependencies and unchanged crates across lanes. Reuse lanes: the campaign host's disk is ext4, so a new worktree cannot clone a warm target.
- **Admission.** On the campaign host, builds and test runs go through `cpu-slot` and `agent-admit`. Plan for 4 to 6 lanes: on 2026-12-25 it had 36 of 60 GB of memory available.
- **Compiler.** Compare stock rustc and Forge on the real crates at H3.
- **Limits, to be corrected by the first measurement.** 5 s from a builtin edit to a rerun failing case, 15 s after a runtime edit, 60 s for `make unit`. If one change of layout does not reach them, stop for the owner.

## Scope of test262

Of the pinned suite, 93,004 cases in 48,427 tests are admitted. The rest is left out for these reasons, with counts in `conformance/suite.tsv`: V8 itself fails, skips or is unsteady; V8 has not shipped the feature; the test needs threads with shared memory; or it covers Intl, which waits for H6.

## Evidence for the harness

- `tools/climb/tests/harness.rs` runs engines that cheat: always success, always SyntaxError, recognising a path, reading a test's metadata, answering only negative tests. It also covers hangs, crashes, early exits, edited suites, edited tables, and units that stray or are unfinished. All are caught.
- Node 26.14.0 behind `tools/climb/tests/node-shell.mjs` passed all 1,045 cases of `built-ins/Map`, `built-ins/Promise/all`, `language/statements/for-in`, `harness` and `annexB/language/literals` on 2026-12-25. After the harness began to hide metadata, it passed 659 of 660 cases of `harness`, `language/comments`, `built-ins/Map/groupBy` and `built-ins/Function/prototype/toString`; the other is a module, which the adapter does not support. The full suite was not run.

To grade Node yourself, put this in an executable file and pass it to `climb run --engine FILE`:

    #!/bin/sh
    exec node /path/to/tools/climb/tests/node-shell.mjs "$@"

## Known limits

- The harness cannot cap an engine's memory. H2 should give the shell a heap limit.
- A test that imports files runs under its real path, with its metadata. Only the lint and the review stop an engine from recognising it.
- The harness is built for careless workers, not hostile ones: building and grading runs their code with your rights.
