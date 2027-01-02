# Vanadium

If you were given a unit, read [docs/worker.md](docs/worker.md) and the output of `make brief U=UNIT`. They name anything else you need.

Otherwise start with the [roadmap](docs/roadmap.md) and [work tickets](work/tickets/). Check ticket dependencies and decisions before starting.

## Rules

- [docs/architecture.md](docs/architecture.md) is binding for all engine code.
- Heavy work runs on Threadripper, as the roadmap's Resume section describes. No heavy build or full suite run on a busy host. On a shared host, limit jobs with `CPU_SLOT_COUNT` or `--jobs`.
- Engine crates never reach the system. Files, network, processes and the clock come from the embedder.
- Do not read, copy or translate Hemoglobin's source. It is GPL. V8's source is the JavaScript reference.
- Nobody but `make land` writes `conformance/passing` or `conformance/landed.tsv`.
- `make check` passes before every commit to `main`. Do not run formatters.
- Scratch goes under `.work/`, which may be deleted at any time.
