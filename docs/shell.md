# The engine's shell

`vsh` runs scripts for the harness. This page is the whole interface between them.

    vsh [--no-can-block] [--gc-stress] [--max-heap=MIB] [--script=PATH | --strict=PATH | --module=PATH]...

The sources run in order in one realm. After each one the shell runs all pending jobs.
With no sources it prints nothing. Use `vsh -h` for examples and
`vsh --version` for the build revision. Both work without an engine
thread. The shell requires Unix. Use `--script=-file.js` for a filename
that starts with a dash.

Ctrl-C (SIGINT), SIGTERM, SIGHUP and SIGQUIT request termination of the
running agent and skip later sources. The shell reports interruption on
standard error and re-raises the signal after cleanup. The parent receives
signal death (shell status 130 for Ctrl-C). Discard partial output. A
second signal takes its default action immediately, including during a
blocking read or write.

Both test shells leave fatal signals to the runtime and kernel. They
have no terminal modes or persistent transactions to undo. A crash
must reach the harness as the original signal, without attempting
to unwind a potentially damaged engine. The safe signal interface
forbids registering handlers for SIGILL, SIGFPE and SIGSEGV. Rust's
stack guard can reset the disposition of SIGSEGV and SIGBUS and
return to retry a fault. Compare each signal with an unmodified
Rust process when testing with a software-generated signal.

`make check` also exercises the built commands. It waits for the
termination handler in each child's Linux `/proc` status, keeps a
script pipe open or a version write blocked and delivers the six
fatal signals. It disables core files in these children. Each must
exit by the requested signal within five seconds, without a notice.

| Argument | Meaning |
|---|---|
| `--script=PATH` | Run a classic script |
| `--strict=PATH` | Run a classic script as strict code |
| `--module=PATH` | Run a module; imports resolve relative to the file |
| `--no-can-block` | The agent may not block |
| `--gc-stress` | Collect at every allocation and overwrite freed cells |
| `--max-heap=MIB` | Heap limit; 1024 if absent |

## Comparing musl and Crabc

The control shell can use either C library on x86-64. Keep the
same target, Rust compiler and interpreter. The
[XSH linker](https://github.com/laputa-systems/xsh/blob/9fd9ac281543b19bac8185f9e06364c143705d50/dev/crabc-linker.sh)
selects startup objects, libc, builtins and unwind from its
[static product](https://github.com/joshuarli/crabc/releases/tag/release-d783a6435c41f0878d7556039c93f2fdb12867ba).
Apply the linker and `link-self-contained=no` together, only for
target compilation. Applying a cross linker to a host build script
can bring in two copies of the startup objects.

Use a prepared checkout with `target/debug/climb` and the pinned
suite. In the checkout root, set `TMPDIR=$PWD/.work/tmp` and
`XSH_SOURCE` to the local XSH checkout. Run these commands under
[admission and CPU slots](roadmap.md#resume) on an idle Threadripper.
The original comparison used two slots per run.

```sh
set -eu
dir=$(mktemp -d "$TMPDIR/abi.XXXXXXXX")
target=x86_64-unknown-linux-musl
file=crabc-static-$target.tar.xz
pin=d783a6435c41f0878d7556039c93f2fdb12867ba
gh release download "release-$pin" -R joshuarli/crabc -p "$file" -D "$dir"
printf '%s  %s\n' 2e611be906e0bf2ad5ba00bbcbd7ed9b4cfbbb381ad96c374dcdb9af2a6bd888 "$dir/$file" | sha256sum -c -
export XSH_CRABC=$dir/product
mkdir "$XSH_CRABC"
tar -xJf "$dir/$file" --strip-components=1 -C "$XSH_CRABC"
linker=$dir/linker
git -C "$XSH_SOURCE" show 9fd9ac281543b19bac8185f9e06364c143705d50:dev/crabc-linker.sh >"$linker"
chmod +x "$linker"
VANADIUM_REVISION=$(git rev-parse --short=12 HEAD)
export VANADIUM_REVISION
export CARGO_BUILD_JOBS="$CPU_SLOT_COUNT" RUSTC_WRAPPER=kache
for runtime in musl crabc; do
    export CARGO_TARGET_DIR=$dir/$runtime
    unset RUSTFLAGS
    if test "$runtime" = crabc; then
        export RUSTFLAGS="-C linker=$linker -C link-self-contained=no"
    fi
    cargo test --locked --offline --release --target "$target" -p vsh
    cargo build --locked --offline --release --target "$target" -p vsh
    bin=$CARGO_TARGET_DIR/$target/release/vsh
    readelf -l -d "$bin" >"$CARGO_TARGET_DIR/elf"
    rg PIE "$CARGO_TARGET_DIR/elf"
    if rg 'INTERP|NEEDED' "$CARGO_TARGET_DIR/elf"; then exit 1; fi
    unshare -Urnp --mount-proc --kill-child prlimit --core=0:0 -- \
        target/debug/climb run --engine "$bin" --jobs "$CPU_SLOT_COUNT" \
        --failures 93004 >"$dir/$runtime.log"
    tail -1 "$dir/$runtime.log"
done
cmp "$dir/musl.log" "$dir/crabc.log"
```

Inspect `vsh.crabc-link-trace` below the Crabc target directory.
The CRT objects, `libc.a`, `libcrabc-builtins.a` and
`libcrabc-unwind.a` must come from the extracted product. Compare
the full non-passing IDs and reasons even when both commands exit
successfully. A timeout in either mode is a difference.

## Result

| Exit | Meaning | Last line on standard error that starts with `vsh: ` |
|---|---|---|
| 0 | Every source finished | |
| 1 | An exception was not caught | `vsh: uncaught PHASE CONSTRUCTOR: MESSAGE` |
| 1 | The shell could not start the engine or read a file | A diagnostic without the `uncaught` prefix |
| 2 | Wrong arguments | |
| 3 | The engine lacks something | `vsh: unsupported NAME` |
| 4 | The heap limit was reached | `vsh: out of memory` |

The harness counts 4 and anything else, a signal included, as a crash. PHASE is `parse`, `resolution` or `runtime`. CONSTRUCTOR is the `name` of the exception's constructor. NAME is short and stable, such as `Array.prototype.flat`: the harness counts cases by it.

An engine that lacks a feature must say so with exit 3. It must not guess, return `undefined` or panic.

## Globals

- `print(text)` writes one line to standard output.
- `$262` is the host object that test262's `INTERPRETING.md` defines, without `agent`.

## Test262 pass reporting

`climb run --passes` prints `SUITE/PATH#MODE: pass` for each actually
passing case, in graded result order, before the usual failure report and
summary. It includes all passing modes, independently of `--failures`.
Without the flag, individual passes are not printed. The flag does not
change selection, trust checks, retries, grading or exit status: a run
still fails for regressions, not merely for a newly failing case. It is
accepted only by `run`.

## V8 scripts

Use `climb mjsunit` for a second, independent report on ordinary
JavaScript. The command verifies the V8 pin, inventories the scripts
under `test/mjsunit` and accepts repository-relative test selectors
starting with `mjsunit/`. In a fresh shell per case it loads V8's
`mjsunit.js` and the original source in order. The grader requires
both a positive assertion and a failing assertion recognized as
`MjsUnitAssertionError` before crediting ordinary successes. The
usual end marker, deadline and output limits apply. A shell that
fails either control earns no passes. The helper and its numeric
fuzzing variant do not count as tests.

For `climb run`, `climb mjsunit` and `climb intl`, Ctrl-C or SIGTERM stops new cases,
kills and reaps the active shells and removes their scratch directories.
A second signal forces exit. The first signal is raised again after
cleanup, so Ctrl-C gives status 130. In an unfiltered `climb run`
this also covers the web contracts that follow Test262. Stopping
the last page does not turn an interrupted capture into a failed
case. Discard any printed rows and restart the batch from the
beginning.

After [building the harness](roadmap.md#resume) on Threadripper, set
`SHELL_UNDER_TEST` to the absolute path of an executable implementing
this interface. For the [static page-linked shell](https://github.com/laputa-systems/manganese/tree/97e92db3/oracle/harness/engine-page#collector-and-page-lifetime),
use the environment below.

```sh
export TMPDIR="$PWD/.work/tmp" SHELL_UNDER_TEST
export LIBJS_JIT=off LIBWASM_JIT=off MANGANESE_PAGE_TABLES=1
export LIBGC_MARKER_THREADS=1 LIBGC_PRIMITIVE_STORAGE_CAGE_GIB=16
agent-admit --memory-max 2G --wait 30m -- cpu-slot run --cpus 2 -- \
    unshare -Urnp --mount-proc --kill-child prlimit --core=0:0 -- sh -ec '
        exec target/debug/climb mjsunit --engine "$SHELL_UNDER_TEST" \
            --jobs "$CPU_SLOT_COUNT" --failures 10000
    '
```

Insert `mjsunit/es6/array-concat-arity.js` after the command name for
one runnable file. A deferred file or a failed case makes the command
fail. Full results stay separate from test262 totals, workers and
the protected pass ledger.

The first pass selects unflagged synchronous scripts at the top
level and under `es6/`. It defers modules, explicit V8 configuration,
custom setup, named status patterns and scripts with markers for
asynchrony, agents or shell services. This is conservative source
screening. It can defer an ordinary test for a comment or local
identifier. A missing host call that escaped screening counts as a
failure. There is no general d8 emulator. Two global patterns in
`mjsunit.status` apply only to no-trap Wasm and non-x64 snapshot
variants. The ordinary x64 run ignores those blocks and holds the
remaining named patterns for review. No deferred file is an exclusion
from the product scope.

## Internationalization

Use the [same environment and command](#v8-scripts) with `intl`
in place of `mjsunit`. With no selector it accounts for the whole
`intl402` directory of the pinned test262 checkout. Add
`test262/intl402/NumberFormat` for a single family.

The grader checks the file count against the language suite's
`intl-later` total. It lifts that one directory rule for this run,
then classifies each script with the remaining rules, including the
pinned V8 expectations. Runnable scripts use the usual test262
helpers, modes and outcome checks. The report counts deferred files
separately from executed cases. Any deferred file or unsuccessful
case makes the command fail. Neither this report nor a browser
comparison of locale data changes the language suite or its ledger.

Several graders can share a checkout across PID namespaces. Each
reader reserves a private file for Git to hash. Writers reserve
separate files and publish cache entries by renaming them after a
complete write.
