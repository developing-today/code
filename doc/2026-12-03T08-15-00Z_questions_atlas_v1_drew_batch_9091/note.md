# Atlas v1: the questions only Drew settles, in one batch (#9091 box 4)

> **2026-12-04 reconciliation (#9091, task 15341):** the batch below is the
> dated historical record, not a person-answer gate. Current mill decisions,
> explicit alternatives, recommendations and reversible defaults are in the
> [program questions register](../2026-11-13T00-20-00Z_design_atlas_v1_program/questions.md).
> Per [FDR-0013](../decisions/FDR-0013-no-owner-decision-gates.md), routine
> choices are made by the owning workstream. Box 4 accepts questions answered
> **or** batched with options and a recommendation; neither #9091 nor its
> queue task waits for a reply. This design-only reconciliation enables no
> schedule, ingestion source, backfill or retention operation.

## 2026-12-03T08:15:00Z batch: two starred questions, six gated switches, one conditional

This is box 4 of [#9091](https://github.com/developing-today/code/issues/9091): every open question in the Atlas v1 design set that needs Drew, in one place, each with its options and the owning design's recommendation. The [design-set ledger](../living/atlas-v1-design-set-ledger.md) links each design.

Nothing here waits on an answer to keep building. Each question already has a default in effect, and every default is the safe one: dry-run, off, or unchanged. An answer turns something on or confirms the default.

## 1. Starred in proto §K

### Q1. Archived answers: forever, or forever with compaction? (§G, #9099)

Source: [query-as-data design](../2026-12-02T22-57-34Z_design_atlas_query_as_data_9099/note.md) §4.5 and §8 Q1; [proto §K](../2026-11-12T23-59-00Z_design_atlas_v1_proto/note.md).

- **A. Forever, uncompacted.** Every execution of every query is kept as served.
- **B. Forever with compaction (recommended).** Every answer is kept. Consecutive executions in one series with the same served set and the same versions digest are kept as the first, the last and a count. Nothing is deleted; compaction runs through the #6041 rule engine's dry-run, then the `live-cold` modes.
- **C. A time window.** Answers older than a set age are retired.

Why B: the design's measured sizes put archived answers under 3 GB a year compressed even at 10,000 queries a day, so A is affordable too. B loses no comparison, because the collapsed executions are identical answers. C defeats the proto's purpose for the archive: diffing a query's answers across time as the corpus, embedder and planner change.

In effect now: the `query-archive` class runs in dry-run, so nothing is compacted or retired.

### Q2. Delete Protection: any database that must stay deletable? (§B, #9093)

Source: [backup mesh design](../2026-11-23T16-34-18Z_design_backup_mesh/note.md) §1 and §7; proto §K.

- **A. No exceptions (recommended).** Delete Protection stays on for every Turso database.
- **B. Named exceptions.** Each exception names the database and why it must be deletable without first turning protection off.

Why A: protection is on for all 42 databases, verified per database on 2026-11-17, and the backup mesh design records no exceptions. A deliberate delete stays possible by turning protection off for that one database first.

In effect now: A.

## 2. Gated switches from the ingestion design (§E, #9097)

Source: [continuous-ingestion design](../2026-12-03T03-25-00Z_design_atlas_continuous_ingestion_9097/note.md) §7. Each is a separate yes or no. The default for every one is off.

| #   | Switch                                                 | Recommendation                                                                                                                       |
| --- | ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------ |
| Q3  | Turn ingestion schedules on (#7969)                    | Yes: one timer family on the laptop, a 15-minute drain plus the hourly and daily slots, each running `atlas-sweep run-once` per leg. |
| Q4  | Ingest OpenCode reasoning text (sources inventory §4c) | Yes, as the opt-in `reasoning` chunk kind, after the plain-text OpenCode leg is live.                                                |
| Q5  | Slack channels                                         | Each channel on the allowlist is its own approval.                                                                                   |
| Q6  | Gmail and Drive (sources inventory §6)                 | No leg until Drew decides. The design makes no recommendation.                                                                       |
| Q7  | Backfills past the #6019 bound, including first passes | Each backfill is its own approval. The design makes no recommendation.                                                               |
| Q8  | Widen the ID leg beyond Drew's own identities          | Not asked yet: it waits on #13583.                                                                                                   |

## 3. Conditional, not yet asked

### Q9. Which second embedder, if two pass the oracle (§A, #9092)

Source: [search v1 design](../2026-12-02T23-02-56Z_design_atlas_search_v1_9092/note.md) §8 Q3. This becomes a question only when the benchmark shows two candidates passing. Default: the cheaper self-hostable one.

## 4. Settled without Drew

The other proto §K questions have owners other than Drew, recorded in their designs:

- **Staleness window (§A):** 10 minutes, tuned from the promote-cadence measurement by amendment.
- **Thinking-trace ingestion (§E):** decided on evidence; it reaches Drew only through Q4.
- **§G's other questions** (embeds for FTS-only queries, hashing the executable on start, where the registry sits): each names its workstream owner.

## 5. How an answer lands

An answer is recorded on #9091 and in the owning design by a dated amendment, and the ledger notes it. A yes to Q3 to Q7 is carried out by the slice that owns that switch, and nothing turns on without it.
