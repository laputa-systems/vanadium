# Coordinating

You hand out units, land them and keep the tables true. You do not write unit code.

## Loop

1. Consult [typed tickets](../work/tickets/) and their decisions and dependencies. A ticket does not itself grant a lease or dispatch authority.
2. For an authorized legacy unit, check for conflicting active `hill/*` branches and scopes. Reuse an available lane and create its `hill/UNIT` branch from main. This is an operational reservation, not a ticket state.
3. Give a worker the lane's path and the unit's name. `AGENTS.md` leads it to the rest.
4. Review the branch, then `make land U=UNIT`. It merges, builds, grades with the tools of `main`, records the passing cases, runs `make check` and pushes. If any step fails, `main` stays as it was.
5. After ten landings, or after a change to a crate that others use, run everything: `make run`.

`make conformance` reports coverage from the protected tables, not work readiness. A unit with no unprotected cases still needs its crate tests and review.

## Review

The harness catches wrong results, not bad code. Read each branch for:

- code that recognises a test
- a private copy of something shared
- a feature that is missing but not reported as unsupported
- a header line that claims a port the file does not contain

## Tables in `conformance/`

| File | Holds | Who writes it |
|---|---|---|
| `units.tsv` | Grading inventory: tier, needed units, files, cases, V8 paths. The longest case path owns a test; tickets schedule work | Coordinator |
| `waiting.tsv` | Cases that need a unit which has not landed. The wait ends when it lands | Coordinator |
| `landed.tsv`, `passing/` | Landed units and passing cases | `make land` |
| `exclude-*.tsv` | Cases the engine need not pass, each with a reason | Owner's decision |
| `suite.tsv` | Count and digest of the admitted cases | `climb baseline`, after such a decision |
| `web.tsv`, `wpt.digest`, `wpt-ref.digest` | Non-overlapping WPT paths, owners, protocols, document and case counts, and blob IDs of the [verified targets](page-shell.md#grading-a-page) | Coordinator |
| `web-contracts.tsv` | Exact WPT documents that block a landing, by protocol | Coordinator |
| `not-needed.tsv` | V8 files outside the project | Coordinator |

When a worker shows that a case needs another unit, add it to `waiting.tsv`.
The case still runs and must pass or report an unsupported feature until
the dependency lands. A crash, ordinary failure, unproven pass or timeout
blocks acceptance. A timed-out unit case gets one isolated retry with the
same limit and the same controls. Every recorded pass stays protected.

Schedule web work around a retained operation and the relevant standard.
Require a regression that fails before the change and the affected
shell or client behavior. Exercise malformed inputs and limits. If a
browser disagrees with the standard, record the difference. Hydrogen
decides retained consumer compatibility where the standard leaves room.

The complete pinned WPT target is a canary. Run `make web` after a
change to the harness or a shared web algorithm and at qualification.
Compare by document and assertion identity. Report unsupported features,
unproven controls, mismatches, timeouts and crashes separately. Investigate
any loss. Promote a discriminating example with its fix. If it requires
an unsupported harness, start with a native or page fixture. A crash,
incorrect success or lost accepted behavior blocks acceptance.

`make contracts` checks every protected WPT document even before
the area's unit lands. So do `make land` and a full `make run`.
Use one row per protocol and path. A case can enter only with a
passing control and a verified result. Review additions alongside
the consumer or algorithm they specify. Keep all accepted rows.
Area units run these contracts during `make unit`. They also have to
pass every applicable case in every assigned area. The verified target
marks these cases as Hydrogen or standard. Keep the observation rows.
A missing implementation or control never changes applicability.
Review the coverage of each kept operation and its client before
accepting the unit.

At release, run `make qualify-web` against the candidate. It requires
a reviewed contract for each area, all corresponding units in the
landing ledger and a fresh pass of all applicable cases. Record the
number of areas with all cases passing and the equal-area mean from
the full canary. Publish the raw counts too. Run the product journeys
separately.

The port ledger (`target/debug/climb ledger`) comes from the header lines of the engine's files. It shows progress. Cases decide when work is done.

## When a unit is stuck

The second failed attempt goes back to you: split the unit, fix the shared code yourself, or give it to a stronger agent. After a third, leave it unclaimed and add the smallest reproducer to its ticket.

When the same kind of mistake appears twice, turn it into a lint in `tools/climb/src/lint.rs` or a test in `tools/climb/tests/harness.rs`.
