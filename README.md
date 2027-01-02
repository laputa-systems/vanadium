# Vanadium

A native web engine in Rust for a small personal browser. The JavaScript interpreter runs a subset of test262. A second shell grades pages against web-platform-tests.

- [Roadmap](docs/roadmap.md): design, results and procedures
- [Work tickets](work/tickets/): the authoritative open work and prerequisites
- [Architecture contract](docs/architecture.md): what all engine code builds on
- [Worker protocol](docs/worker.md): how to finish one unit of work
- [Coordinating](docs/coordinating.md): how to hand out, land and review units
- [Shell interface](docs/shell.md): what the harness expects of the engine's program
- [Running a page](docs/page-shell.md): local resources, page dumps and grading

## Start

    make sources    # fetch the pinned V8 and test262 trees, about 400 MB
    make check      # build, lint, test the harness and check the tables
    make conformance # read the conformance ledgers, not a work queue

Needs Git, Rustup and ShellCheck. The harness has no Rust dependencies.

## License

BSD 3-Clause; see [LICENSE](LICENSE). Ported files keep V8's notice, which is the same license.
