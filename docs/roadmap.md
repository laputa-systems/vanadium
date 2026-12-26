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

The pilot passes when 8 of 12 units land, no landed case is later lost and the coordinator edits no worker code.

DOM, CSS and layout get their own steps and their own suite after H2 fixes the crate borders.

## Scope of test262

Of the pinned suite, 93,004 cases in 48,427 tests are admitted. The rest is left out for these reasons, with counts in `conformance/suite.tsv`: V8 itself fails, skips or is unsteady; V8 has not shipped the feature; the test needs threads with shared memory; or it covers Intl, which waits for H6.

## Evidence for the harness

- `tools/climb/tests/harness.rs` runs engines that cheat: always success, always SyntaxError, recognising a path. It also covers hangs, crashes, early exits, edited suites, edited tables, and units that stray or are unfinished. All are caught.
- Node 26.14.0 behind `tools/climb/tests/node-shell.mjs` passed all 1,045 cases of `built-ins/Map`, `built-ins/Promise/all`, `language/statements/for-in`, `harness` and `annexB/language/literals` on 2026-12-25. Modules are unsupported there, and the full suite was not run.

To grade Node yourself, put this in an executable file and pass it to `climb run --engine FILE`:

    #!/bin/sh
    exec node /path/to/tools/climb/tests/node-shell.mjs "$@"

## Known limits

- The harness cannot cap an engine's memory. H2 should give the shell a heap limit.
- A module test runs under its real path, because its imports are relative. Only the lint and the review stop an engine from recognising it.
