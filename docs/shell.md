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
