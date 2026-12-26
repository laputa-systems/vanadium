# Roadmap

## Status

**2026-12-26: the harness (H1) and the [architecture contract](architecture.md) (H2) are done. No engine code exists.** H3 starts when the owner accepts the contract.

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

- The engine replaces both V8 and Blink. It has no V8 C++ API.
- JavaScript follows V8 15.6.75.27, the version in the Hydrogen oracle. DOM, CSS and layout will follow the standards, graded by the web-platform-tests that Hydrogen passes.
- Interpreter only. A compiler is considered when measured sites need one.
- While there is no compiler, renderer processes may not map executable memory.
- The engine reaches the system only through its embedder. Between processes there is one typed protocol, and the browser side treats every message as hostile.

## Steps

| Step | Result | Stops for owner |
|---|---|---|
| H1 | Harness, pinned sources, tables and controls | done |
| H2 | Architecture contract, reviewed by a second strong agent | Yes: accept it |
| H3 | [The core](#h3-the-core), by strong agents | |
| H4 | Dry run of the worker loop, then a pilot with four worker lanes on 12 builtin units | Yes |
| H5 | Every admitted test262 case; add V8's mjsunit as a second suite | At milestones |
| H6 | Intl for en-US, then Wasm | |

The pilot passes when 8 of 12 units land, no landed case is later lost, the coordinator edits no worker code and review finds no gamed result. Otherwise fix the briefs or the crate borders and repeat once. A second failure means stronger workers or a stop.

DOM, CSS and layout are steps W1 and D1 in Manganese's roadmap. They use this repository and this loop.

### H3: the core

Expert units, one agent each, at most four at a time:

1. `heap`, `numbers`, `parser` and `regexp-engine`, side by side. The parser calls `js-numbers` and `js-regexp`, so settle those two crates' public functions first.
2. `runtime`, as soon as `heap`, `numbers` and `regexp-engine` have landed. It includes every type in `src/types/`, because workers may not write there.
3. `core`, after `runtime` and `parser`. It must run test262's own helper files, because every other case needs them.
4. The coordinator commits the skeleton that the contract describes under Bytecode and execution. Node can list the names, lengths and attributes.

Requirements beyond the units' own acceptance:

- **First script early.** Get `print(1 + 2)` through all layers before any layer is complete. Then a function call, then an exception.
- **Heap review.** A second expert reads all of `js-heap`. Its tests include: a container held only by a local variable, a pointer to the end of a cell, references in the frame of the caller of `Context::new`, a value kept as `f64`, and characters borrowed while allocating. They run in debug and optimized builds, and each fails when the stack scan is off.
- **Stress.** Measure `climb run --gc-stress` and add it to `make unit`, for all of a unit's cases or a sample.
- **Speed.** Measure the build limits below on Threadripper, with stock rustc and with Forge.

H3 is done when `make next` offers the 12 pilot units and the build limits hold.

## Build loop

- **Layout.** Crates without a heap come first: numbers, regexp, parser. Then one small, stable runtime crate. Then the interpreter and one crate per builtin family. A builtin edit must not rebuild the runtime.
- **Lanes.** Each lane keeps its own target directory, and nothing shares a live one. kache serves dependencies and unchanged crates across lanes. Reuse lanes: the campaign host's disk is ext4, so a new worktree cannot clone a warm target.
- **Admission.** On the campaign host, builds and test runs go through `cpu-slot` and `agent-admit`. Its agents share 24 processors and 32 GB, so plan for 4 to 6 lanes of 4 processors and 4 to 5 GB.
- **Compiler.** Compare stock rustc and Forge on the real crates at H3.
- **Limits, to be corrected by the first measurement.** 5 s from a builtin edit to a rerun failing case, 15 s after a runtime edit, 60 s for `make unit`. If one change of layout does not reach them, stop for the owner.

## Scope of test262

Of the pinned suite, 93,004 cases in 48,427 tests are admitted. The rest is left out for these reasons, with counts in `conformance/suite.tsv`: V8 itself fails, skips or is unsteady; V8 has not shipped the feature; the test needs threads with shared memory; or it covers Intl, which waits for H6.

## Evidence for the harness

- `tools/climb/tests/harness.rs` runs engines that cheat: always success, always SyntaxError, recognising a path, reading a test's metadata, answering only negative tests. It also covers hangs, crashes, early exits, edited suites, edited tables, and units that stray or are unfinished. All are caught.
- Node 26.14.0 behind `tools/climb/tests/node-shell.mjs` passed all 1,045 cases of `built-ins/Map`, `built-ins/Promise/all`, `language/statements/for-in`, `harness` and `annexB/language/literals` on 2026-12-25. After the harness began to hide metadata, it passed 659 of 660 cases of `harness`, `language/comments`, `built-ins/Map/groupBy` and `built-ins/Function/prototype/toString`; the other is a module, which the adapter does not support.
- On Threadripper (x86-64 Alpine), the full suite against Node took 4 min 23 s on 20 processors and 0.8 GB, on 2026-12-26: 91,278 of 93,004 cases passed. The adapter lacks modules (713 cases) and dynamic import (about 560 failures). Most of the other 450 failures are features newer than Node's V8 14.6, such as `Iterator.zip`. The rest were not looked at one by one.

To grade Node yourself, put this in an executable file and pass it to `climb run --engine FILE`:

    #!/bin/sh
    exec node /path/to/tools/climb/tests/node-shell.mjs "$@"

## Known limits

- Only the engine's own `--max-heap` limits its memory. The harness does not.
- A test that imports files runs under its real path, with its metadata. Only the lint and the review stop an engine from recognising it.
- The harness is built for careless workers, not hostile ones: building and grading runs their code with your rights.
