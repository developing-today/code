# Bedside & Away

Bedside & Away is the project's private shopping, research and decision
workspace: a private-first, multi-person application for tracking concrete
products and the abstract needs they compete to satisfy, with decisions,
annotations, provenance and history preserved as the data evolves. It lives
in `pkgs/bedside-and-away` and runs a dedicated backend of its own — a
Cloudflare Worker API over a dedicated Turso database, reached through a
private Tailscale entry point and a laptop gateway — independent of Atlas,
with no Atlas ingestion. Its stores are personal, shared or explicitly open;
its items carry stable, opaque IDs; and it offers steering — a request for
change or reprioritisation — at every item, selection, category, report
section and whole-store level, plus a general request entry with nothing
selected.

The programme ran through the design mill. The spec is
[#9359](https://github.com/developing-today/code/issues/9359); the design
record is `doc/2026-11-13T07-28-00Z_design_bedside-and-away/` (intake
README, requirement ledger, architecture, plan and review gates), and the
requirement ledger carries 102 stable requirements, BA-001 to BA-102, each
traced to its source statement. A functioning private prototype predates
the intake; its behaviour is evidence for the design review, not a ratified
decision or a finished implementation. The prototype's two live entry
points — the Tailscale-served deployment and the older Sites deployment —
do not share a database, and neither is automatically a synchronised copy
of the other.

## Current state (2026-11-30T11:28Z)

- **Live issue census (`2026-11-30T11:28Z`):** **13** live open
  `epic/bedside-and-away` issues — native parent epic
  [#11967](https://github.com/developing-today/code/issues/11967) (`9`
  sub-issues), spec tracker
  [#9359](https://github.com/developing-today/code/issues/9359), the eight
  workstreams (`BA-W01..BA-W08`, `#9365–#9372`), and three `BA-W01` child
  implementation slices: `#11754`, ready L7 `#11756` (PR `#15761`), and
  `#11757` (which carries an unwired prose dependency `#11757 ← #11754`).
- The design intake landed: PR
  [#9361](https://github.com/developing-today/code/pull/9361) merged on
  2026-11-13. The owner authorised full implementation the same day, as
  recorded in `pkgs/bedside-and-away/WORK-GRAPH.md` and in each workstream
  issue. The design record under `doc/` originally carried the intake-time
  "no implementation approval" framing; that disagreement was reconciled
  on 2026-11-29 in PR
  [#16867](https://github.com/developing-today/code/pull/16867) (closing
  [#16849](https://github.com/developing-today/code/issues/16849)), which
  marked `README.md` and `architecture.md` as superseded by the 2026-11-13
  authorisation while preserving the historical intake text.
- The initial implementation (PR
  [#9379](https://github.com/developing-today/code/pull/9379)) merged, and
  the package now carries component contracts under
  `pkgs/bedside-and-away/design/`, a test suite, and an ephemeral loopback
  harness for local runs. Passing tests are not acceptance: every
  workstream below is still open with its design/build acceptance pending.
- All eight workstreams are open. The release workstream (BA-W07) holds
  the strongest evidence: its tested implementation landed in PR
  [#14289](https://github.com/developing-today/code/pull/14289) (merged
  2026-11-24; the remote run passed all 25 test files), including a
  fixture-level restore rehearsal. What remains there is owner-side
  production setup, a live migration and backup/restore rehearsal, and
  the BA-090, BA-091 and BA-093 dispositions.
- The work graph is deliberately not externally enqueued: internal
  implementation lanes coordinate it, and each issue records that
  disposition so the fleet queue does not create duplicate writers.
- Steering is manual mode: a request produces a versioned, reviewable
  brief. Connected mode — verified delivery to the agent orchestration —
  waits on the endpoint and authorisation review named in the design
  record, and nothing in the current build claims otherwise.

## The workstreams

The spec decomposes into eight workstreams under native parent epic
[#11967](https://github.com/developing-today/code/issues/11967), each one
issue, each scoped to a slice of the requirement ledger (plus `BA-W01` child
slices `#11754`, ready L7 `#11756` [PR `#15761`], and `#11757`):

| Key    | Issue                                                                                                                       | Scope                                          | State on 2026-11-30                                                                 |
| ------ | --------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------- | ----------------------------------------------------------------------------------- |
| BA-W01 | [#9365](https://github.com/developing-today/code/issues/9365) identity, store membership and granular authorisation         | BA-003, BA-043–046, BA-078–089                 | Open; design/build acceptance pending (child slices `#11754`, `#11756`, `#11757`)   |
| BA-W02 | [#9366](https://github.com/developing-today/code/issues/9366) canonical item graph, variants, ordering and annotations      | BA-014–042                                     | Open; design/build acceptance pending                                               |
| BA-W03 | [#9367](https://github.com/developing-today/code/issues/9367) versioned commands, durable history and safe replay           | BA-017–018, BA-035–036, BA-047–051, BA-100     | Open; design/build acceptance pending                                               |
| BA-W04 | [#9368](https://github.com/developing-today/code/issues/9368) defaults, research jobs, evidence and scoped refresh          | BA-059–075                                     | Open; triaged; design/build acceptance pending                                      |
| BA-W05 | [#9369](https://github.com/developing-today/code/issues/9369) decision UX, inventory, receipt staging and reports           | BA-048, BA-052–058, BA-092                     | Open; blocked on BA-W01 to BA-W04 (all four open, so the blocked state is accurate) |
| BA-W06 | [#9370](https://github.com/developing-today/code/issues/9370) general and contextual steering with verified orchestration   | BA-097–100                                     | Open; design/build acceptance pending                                               |
| BA-W07 | [#9371](https://github.com/developing-today/code/issues/9371) backend integration, private release and operational evidence | BA-076–077, BA-090–091, BA-093–096, BA-101–102 | Open; tested implementation landed (PR #14289); production promotion gated, below   |
| BA-W08 | [#9372](https://github.com/developing-today/code/issues/9372) source-list recovery and product-research acceptance gates    | BA-001–013                                     | Open; triaged; design/build acceptance pending                                      |

## The dependency graph

The workstreams' dependencies are **22/22** live native `blockedBy` edges on
GitHub, verified live against the dependency graph on `2026-11-30T11:28Z`
(plus one unwired prose dependency `#11757 ← #11754` among the `BA-W01`
child slices). The live graph, not this snapshot, is authoritative. The
native edges agree exactly with `pkgs/bedside-and-away/WORK-GRAPH.md` and
with each issue's own Dependencies section:

| Workstream                                                           | Blocked by                                             |
| -------------------------------------------------------------------- | ------------------------------------------------------ |
| BA-W01 [#9365](https://github.com/developing-today/code/issues/9365) | — (foundation)                                         |
| BA-W02 [#9366](https://github.com/developing-today/code/issues/9366) | BA-W01, BA-W03                                         |
| BA-W03 [#9367](https://github.com/developing-today/code/issues/9367) | — (foundation)                                         |
| BA-W04 [#9368](https://github.com/developing-today/code/issues/9368) | BA-W01, BA-W02, BA-W03                                 |
| BA-W05 [#9369](https://github.com/developing-today/code/issues/9369) | BA-W01, BA-W02, BA-W03, BA-W04                         |
| BA-W06 [#9370](https://github.com/developing-today/code/issues/9370) | BA-W01, BA-W02, BA-W03, BA-W04                         |
| BA-W07 [#9371](https://github.com/developing-today/code/issues/9371) | BA-W01, BA-W02, BA-W03, BA-W04, BA-W05, BA-W06, BA-W08 |
| BA-W08 [#9372](https://github.com/developing-today/code/issues/9372) | BA-W02, BA-W04                                         |

In layers — identity and commands are the foundation, the item graph
builds on both, and the release workstream fans in from everything:

```
BA-W01 (#9365) ──┐
                 ├── BA-W02 (#9366) ──┐
BA-W03 (#9367) ──┘                    ├── BA-W04 (#9368) ──┬── BA-W05 (#9369) ──┐
                                      │                    ├── BA-W06 (#9370) ──┤
                                      │                    └── BA-W08 (#9372) ──┤
                                      └────────────────────────────────────────┴── BA-W07 (#9371)
```

The diagram compresses: BA-W05 and BA-W06 are each blocked by all of
BA-W01 to BA-W04, BA-W08 by BA-W02 and BA-W04, and BA-W07 by every other
workstream. The table above is the complete edge list.

## Gates

- **Design-mill review gates.** The design record's REVIEW.md sets five
  gates, each with a receipt: source integrity, prototype census,
  component review, implementation mapping, and operational handoff.
  Child implementation issues are published only after the applicable
  component designs and evidence are reviewed, and #9359 stays open until
  coverage and release evidence are reconciled.
- **Production promotion (hands item).** BA-W07's release leg waits on a
  repo-admin creating two GitHub Environments —
  `bedside-and-away-version-upload` and `bedside-and-away-production` —
  with required reviewers and production-scoped secrets and variables.
  The upload, then promote, dispatches cannot run until those exist.
- **External gates retained.** Private source-list material is not a
  public issue payload and cannot be fabricated; provider authentication
  and secret lifecycle, proof from both accounts before account linking,
  and any new audience or security grant each need their own evidence.
  Atlas and Snowflake integration is explicitly deferred, and the
  D1/Turso placement is an interface boundary, not a dual-write or
  synchronisation promise.

## Where its detail lives

- There is no separate Bedside & Away book. The package's own contracts
  live in `pkgs/bedside-and-away/design/` (identity and access, core
  commands, history, reporting, steering and its outbox, release, and the
  release-evidence record), and its work graph in
  `pkgs/bedside-and-away/WORK-GRAPH.md`.
- Design record and requirement ledger:
  `doc/2026-11-13T07-28-00Z_design_bedside-and-away/` — the ledger is
  authoritative for source-by-source requirement coverage.
- Spec, native parent epic, and programme trackers:
  [#9359](https://github.com/developing-today/code/issues/9359) (spec) and
  [#11967](https://github.com/developing-today/code/issues/11967) (native
  parent epic, `9` sub-issues).
- Bedside & Away is not an item on [The merged priority
  list](../priorities/the-merged-list.md); that list is this book's selective
  highest-level view, and this chapter is the programme's home in the
  book.
