# Worker protocol

You finish one unit. A unit is a set of files you may write and a set of test cases that must pass.

For `web-*` units read [Running a page](page-shell.md). Follow the web
standards for these crates. The V8 port rules below apply to JavaScript
only. The ownership, test, lint and commit rules apply to both.
Use `make web T=PATH` to diagnose a WPT document or directory.
`make contracts` runs the reviewed [documents](../conformance/web-contracts.tsv)
that must keep passing. Exercise the algorithm in crate tests, including
the observed failure and a boundary. Check the shell or a browser client
as appropriate. To close an area, run every applicable case for it.
The owning unit must pass those cases as well as the reviewed contracts.
Never edit the tables from a worker lane.

1. **Read** `make brief U=UNIT`. It lists your files, the V8 files to port and your cases.
2. **Look** at one failing case: `make show C='CASE'`. It prints where the test is and what the engine said.
3. **Port** the V8 code that the case needs. Keep V8's order of steps, because scripts can observe it.
4. **Run** the cases near your change: `make run T=test262/built-ins/Map`. Repeat from 2.
5. **Check** with `make unit U=UNIT`. It also runs the lints and the crate tests. When the normal checks pass, it reruns up to three passing cases under forced collection. Reproduce a failure with `target/debug/climb show CASE --gc-stress`. You are done when it ends with `ACCEPTANCE: met`. Commit and stop.

## Rules

- If your files are in a `js-builtins-*` crate or in `js-interpreter`, first read Heap, Exceptions and Builtins in [architecture.md](architecture.md).
- Write only the files in your brief. The check rejects every other change, also to tests, tables and tools.
- Start each file that ports V8 code with a line for each source file:
  - `//! Port of V8 src/builtins/map.cc`
  - `//! Partial port of V8 src/builtins/map.cc: what is missing`
- If your code needs something the engine lacks, report it as unsupported with its name. Never return a wrong value, and never panic.
- Never make code depend on which test runs.
- Do not write a private copy of something the engine has. Search for it first.
- Engine crates cannot use files, the network, processes, threads, the clock or the environment.

## When to stop early

Stop and report after two attempts that made no new case pass, or when a case needs a file you may not write. Commit what works, then say:

- the case, and the last lines of `make show`
- what you tried
- the file or function you think must change

A clear report is a good result. A workaround is not.
