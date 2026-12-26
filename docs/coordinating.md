# Coordinating

You hand out units, land them and keep the tables true. You do not write unit code.

## Loop

1. `make next` lists units that can start, best first. Units marked as owing cases come first.
2. `make claim U=UNIT L=LANE` makes the branch `hill/UNIT` in `.work/wt/LANE`. The branch is the claim. Reuse lanes: each keeps its build directory, so the next build is incremental.
3. Give a worker the lane's path and the unit's name. `AGENTS.md` leads it to the rest.
4. Review the branch, then `make land U=UNIT`. It merges, builds, grades with the tools of `main`, records the passing cases, runs `make check` and pushes. If any step fails, `main` stays as it was.
5. After ten landings, or after a change to a crate that others use, run everything: `make run`.

If `next` says a unit has no open cases, no test specifies it alone. Judge it by its crate tests and its review.

## Review

The harness catches wrong results, not bad code. Read each branch for:

- code that recognises a test
- a private copy of something shared
- a feature that is missing but not reported as unsupported
- a header line that claims a port the file does not contain

## Tables in `conformance/`

| File | Holds | Who writes it |
|---|---|---|
| `units.tsv` | Units: tier, needed units, files, cases, V8 paths. The longest case path owns a test | Coordinator |
| `waiting.tsv` | Cases that need a unit which has not landed. The wait ends when it lands | Coordinator |
| `landed.tsv`, `passing/` | Landed units and passing cases | `make land` |
| `exclude-*.tsv` | Cases the engine need not pass, each with a reason | Owner's decision |
| `suite.tsv` | Count and digest of the admitted cases | `climb baseline`, after such a decision |
| `web.tsv`, `wpt.digest`, `wpt-ref.digest` | Non-overlapping WPT paths, owners, protocols, document and case counts, and blob IDs of the [verified targets](page-shell.md#grading-a-page) | Coordinator |
| `not-needed.tsv` | V8 files outside the project | Coordinator |

When a worker shows that a case needs another unit, add it to `waiting.tsv`.
The case still runs and must pass or report an unsupported feature until
the dependency lands. A crash, ordinary failure, unproven pass or timeout
blocks acceptance. A timed-out unit case gets one isolated retry with the
same limit and the same controls. Every recorded pass stays protected.

Web units owe the entire area listed in `web.tsv`. An exact directory
can have a row for each protocol when both rows name the same owner.
The grader counts each (path, protocol) independently and runs controls
for the selected cases. Subdirectories cannot override an area.
There are no per-case
waits in that table. When a unit lands, its entry in `landed.tsv`
protects the whole area. Every later landing and a full `make run`
recheck the protected areas with the checkout's page shell.

The port ledger (`target/debug/climb ledger`) comes from the header lines of the engine's files. It shows progress. Cases decide when work is done.

## When a unit is stuck

The second failed attempt goes back to you: split the unit, fix the shared code yourself, or give it to a stronger agent. After a third, leave it unclaimed and write the smallest reproducer into the roadmap.

When the same kind of mistake appears twice, turn it into a lint in `tools/climb/src/lint.rs` or a test in `tools/climb/tests/harness.rs`.
