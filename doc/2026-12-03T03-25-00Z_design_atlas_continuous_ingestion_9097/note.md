# Atlas continuous ingestion — design (#9097)

## 2026-12-03T03:25:00Z design: hooks nudge, sweeps land, promote moves the watermark

- **Issue:** developing-today/code#9097, workstream E of the Atlas program (#8983), for the design mill (#9091).
- **Status:** design for implementation.
  - It covers #9097's acceptance item 3: the continuous-update design (hooks, sweeps, watermark) and a recount procedure that cannot freeze silently.
  - Acceptance item 2 is the per-source connector issues. §8 lists them; each is filed as its own issue and linked from Group 7 of the [sources inventory](../atlas-sources-inventory.md).
  - It creates no schedule. Turning schedules on stays Drew's decision on #7969.
- **Builds on:**
  - the [sources inventory](../atlas-sources-inventory.md) (#9097 acceptance item 1), whose §§1–6 decide each source's store, cursor and gate;
  - the [ingestion operations design](../2026-11-09T05-12-00Z_design_atlas_ingestion_operations/2026-11-09T05-12-00Z_design_atlas_ingestion_operations.md) (#6019): source classes, the discover, filter, land, promote order, guardrails and the runbook;
  - the sweep runner core (#7969): `atlas-core/src/sweep.rs`, `sweep_adapters.rs` and the `atlas-sweep` CLI;
  - delta-only ingestion (#6028);
  - the corpus watermark of [search v1](../2026-12-02T23-02-56Z_design_atlas_search_v1_9092/note.md) §5.1 (A4, #18630) and the staleness rule that consumes it (A5, #18631).
- **Leaves alone:**
  - §C's Metadata doctrine and §D's classification rules, which every leg applies as written;
  - re-embedding and mixed embedders, which stay with §A and §C (no flag-day re-embeds);
  - #9084.

## 0. Current state (verified on `main`, 2026-12-03)

- **Runner:** `atlas-sweep` implements the #6019 operator set (`run-once`, `pause-class`, `resume-class`, `dead-letter`, `report`), one lock per (class, host), content-addressed landing and a durable manifest. It creates and enables no schedule.
- **Discovery adapters** (`sweep_adapters.rs`) exist for boot records, reports, statistics reports, finalized `*.session.json` snapshots and allowlisted chat-export folders.
- **Conversation adapters** (`opencode.rs`, `muse.rs`, `claude_export.rs`, through `session_stage.rs`, #14162) and corpus connectors (`memory.rs`, `notes.rs`, `repo_docs.rs`, `reports.rs`, #8626; `github_comments.rs`, #6023) all run by hand.
- **Watermark:** a promote increments `corpus_watermark` inside the merge-manifest transaction, the service reports it in `versions.corpus_watermark`, and the Worker cache judges staleness by it (A4 and A5, both merged).
- **Gap:** no leg runs on its own. Nothing turns a source change into a run, and no record says when the corpus was last counted.

## 1. Goals and non-goals

Goals:

1. Every source in the inventory reaches Atlas without a person starting a run, within its class's latency slot.
2. One write path per source, so a hook and a sweep can never stage the same change twice in two ways.
3. Exactly one corpus-change signal for caches, and it moves only when searchable content changes.
4. Corpus counts that are re-measured on a rule, with a check that fails when they go stale.

Non-goals:

- New source classes or looser inclusion tests. Both stay human decisions under #6019 §2.
- Creating schedules, timers or webhooks. This design names them; enabling them is gated (§7).
- Promotion policy beyond its cadence. The ingest gate (#6057) owns classify, dedup and provenance checks.

## 2. One write path: hooks nudge, sweeps land

A source's sweep is the only code that stages its content. A hook never carries content.

- **Sweep.** Each leg is a `run-once` request for its class and host. It reads from its stored cursor, filters, lands and writes its manifest exactly as #6019 §3 orders, and advances the cursor only after the manifest is durable. Its scheduled slot is the floor: if every hook is lost, the corpus is still at most one slot behind.
- **Hook.** Where a source can tell us it changed, the hook writes a **nudge**: `{class, host, stream, hint, at}`. `hint` names the changed object (a session id, a task id, a delivery GUID) for the run's log; the run ignores it for correctness and always reads from its own cursor.
- **Nudge handling.** The 15-minute drain sweep from #6019 §6 reads pending nudges and starts `run-once` early for each nudged (class, host). Nudges for the same pair within 60 seconds coalesce into one run. A nudge that lands while that pair's run holds the lock is kept for the next drain, not dropped, so a change that arrives mid-run is picked up.
- **Why this shape.** Landing is idempotent by content address, so a duplicate nudge costs one empty run. A lost nudge costs latency, never data. A hook that broke silently shows up as a leg whose runs come only from the schedule, which the run report already records.

Nudges live beside the sweep state (`--state-dir`) as one small file per nudge for laptop sources. A cloud source that cannot write there (the projector Worker) sends its nudge to a fleet queue item instead, and the drain reads that queue. In both cases the nudge is a hint, so losing the store loses only latency.

## 3. Per-source legs

Each row restates the inventory's decision for that source. The inventory section is the source of truth for the store and the cursor; this table fixes the class, the hook and the slot.

| Leg          | Inventory | #6019 class  | Cursor (delta key)                                                                            | Hook (nudge source)                                              | Sweep slot                  | Gate before staging                                             |
| ------------ | --------- | ------------ | --------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- | --------------------------- | --------------------------------------------------------------- |
| Queue        | §1a       | reports      | per (queue, stream) cursor over `tasks`, `events`, `checkpoints`; key task id plus event seq  | `events` append (task transitions)                               | 15 min drain                | internal tier; secret-tier rows held                            |
| PM stack     | §1b       | reports      | the projector's own per-(repo, stream) cursors; aggregator stores by `updated_at`; git commit | projector webhook delivery (GUID log)                            | 15 min drain; boards hourly | internal tier                                                   |
| GitHub       | §2        | code-repo    | per-repo `updated_at` for issues and PRs; commit history; default-branch tree id              | the same projector deliveries                                    | hourly                      | external set stays gated (#6024, #6052)                         |
| Chats        | §3a       | session logs | file identity plus content hash in the export drop dirs                                       | none (no platform hook); a new drop file is noticed by the drain | 15 min drain                | internal tier; secret-tier held                                 |
| OpenCode     | §4a       | session logs | `session_message.time_created`; session id plus highest `seq`; finalized on `time_idle`       | none required; the drain polls the indexed cursor                | 15 min drain                | text parts only; reasoning waits on §4c's approval              |
| ID           | §5a       | session logs | one cursor per author: last staged `seq`, read with `EventStore::event(author, seq)`          | the node's event append, once its API serves ranges              | 15 min drain                | Drew's own identities and sole-member groups only, until #13583 |
| Slack        | §6        | chat logs    | export delta since the last landed cursor, per allowlisted channel                            | none                                                             | hourly                      | channel allowlist, each channel approved by a human             |
| CI history   | §6        | statistics   | workflow run id, ingested when the day's period closes                                        | `workflow_run` completion (nudge only)                           | daily, at period close      | rollups and failure summaries only, never raw logs              |
| Memory, docs | §3b, §6   | reports      | file mtime (already each connector's `updated_at`)                                            | none                                                             | hourly                      | internal tier                                                   |
| Reports      | §6        | reports      | per C8 (#9576, #12304)                                                                        | file close in the watched report roots                           | 15 min drain                | per C8                                                          |

Two rules apply to every leg:

- **Finalized only.** A leg stages an object once its source says it is final: a session idle with no newer message, a closed export file, a closed statistics period. Open objects are held (`Hold(None)` in `sweep.rs`), never staged half-done.
- **Deletions.** A leg that sees a source object disappear records it on the same diff and reports it; it never deletes staged or promoted content itself (#6019 §3).

## 4. Watermarks

Three values move during ingestion. Only one of them is the corpus-change signal.

1. **Source cursor** (per leg, per stream). Lives in the sweep state. It says how far a leg has read its source. It advances after the batch manifest is durable, and it never leaves the ingestion side.
2. **Staged backlog.** The count of manifested batches not yet promoted, per class. It is a health number for the run report, not a signal anyone caches against.
3. **`corpus_watermark`** (A4). It increases by one when a promote lands new or changed chunks in a shard the serving path reads. It is the only value caches compare (A5).

**This settles #9097's rule** that "the ingest watermark is the corpus-change signal that workstream A's cache policy consumes": the signal is `corpus_watermark`, moved by promote, because staged content is not searchable and a cache keyed on source cursors would go stale on changes no reader can see.

Consequences:

- A run that lands nothing does not touch `corpus_watermark`.
- A promote that changes no chunk does not touch it either (A4's "new or changed chunks").
- **Promote cadence.** Each bump makes every cached entry stale. So promotion coalesces: the gate promotes all ready batches together once per hourly slot, giving at most one bump an hour in steady state. A batch whose source class is latency-sensitive (session logs, reports) may ask for the next slot early through the same nudge mechanism; it still produces one bump. This keeps A5's staleness window meaningful.
- The run report records, per run, the cursor range and whether its batch has been promoted, and with which `corpus_watermark`. That joins a cache's view ("the corpus moved at watermark N") back to the sources that moved it.

## 5. Recount and freeze detection

The inventory's recount procedure (its "Recount procedure" section) becomes the standing [corpus recount runbook](../living/atlas-corpus-recount-runbook.md), which also gathers the per-source recount commands that §§2–5 of the inventory added. Two mechanisms keep counts from freezing again:

1. **Census on promote.** Each promote writes a census row in the same transaction as the watermark bump: `{corpus_watermark, measured_at, per-shard sessions, messages, chunks}`. A published number is always a census row, so it always carries the time it was measured.
2. **Stale-census check.** A check, run by the drain sweep's report step, fails with `runbook/census-stale` when any leg's source cursor advanced after the newest census row and that row is older than 7 days. It also fails when a publish repeats the previous publish's counts with no newer census row. The runbook's manual recount resets the check by writing a census row with `kind=manual`.

The manual runbook stays the tool for stores the sweep does not read (queue tables, PM stores, boards), whose numbers need store credentials.

## 6. Failure and recovery

Unchanged from #6019 §6: per-item quarantine, three strikes to the dead-letter list, `overlap-skip`, target-down pauses, and backfill bounds (7 days or 10,000 items need human approval). Two additions:

- **Cursor behind a cut.** A source that prunes history (ID's `prune_behind_cut`, queue retention) can leave a cursor behind what still exists. The leg records the gap as a gap in its manifest (`reason_code` stays from the closed set; the gap is a manifest note) and continues from the oldest available position. It never invents the missing objects.
- **Hook outage.** A leg whose last nudge-started run is more than three slots old while its source cursor still advances is reported as `hook-silent` in the cycle report. Nothing pauses; the schedule floor keeps the leg current.

## 7. What stays gated

Each needs a human decision before it is enabled. They go to Drew in one batch through #9091's open-questions step, each with this design's recommendation:

- **Turning schedules on** (#7969): recommend one timer family on the laptop that runs the drain every 15 minutes and the hourly and daily slots, each calling `atlas-sweep run-once` per leg.
- **Reasoning text from OpenCode** (inventory §4c): recommend the opt-in `reasoning` chunk kind, after the §4a leg is live.
- **Slack channels:** each channel on the allowlist is its own approval.
- **Gmail and Drive** (inventory §6): no leg until Drew decides.
- **Widening the ID gate** beyond Drew's own identities: waits on #13583.
- **Backfills** past the #6019 bound, including each leg's first full pass.

## 8. Implementation slices

Each leg is one issue with its own acceptance criteria. Every leg delivers a `run-once` request builder for its class, a dry run that prints what it would stage, and fixtures; none enables a schedule.

| Slice | Leg                                               | Issue  |
| ----- | ------------------------------------------------- | ------ |
| E1    | Queue leg (inventory §1a)                         | #18759 |
| E2    | PM-stack leg (§1b)                                | #18760 |
| E3    | GitHub objects leg: bodies, commits, files (§2)   | #18761 |
| E4    | Chats leg: Muse and Claude export drops (§3a)     | #18762 |
| E5    | OpenCode leg (§4a)                                | #18763 |
| E6    | ID event-log leg (§5a)                            | #18764 |
| E7    | Slack chat-logs leg (§6)                          | #18765 |
| E8    | CI history statistics leg (§6)                    | #18766 |
| E9    | Nudge spool and drain coalescing (§2)             | #18767 |
| E10   | Census row on promote and stale-census check (§5) | #18768 |

Existing issues that already own a leg, linked rather than refiled: #6023 (GitHub comments, done), #8626 and #8622 (memory, notes, repo docs, research reports, done), #9576 and #12304 (reports and pages), #14162 (conversation adapters, done).

## 9. Verification

- §2: a model test over a nudge sequence (duplicate, lost, mid-run arrival, burst within 60 seconds) shows the staged state equals a schedule-only run's state, and counts the runs started.
- §4: a test that a run landing nothing, and a promote changing no chunk, both leave `corpus_watermark` unchanged; and that two batches promoted in one slot produce one bump.
- §5: a test that the stale-census check fails on an advanced cursor with a census older than 7 days, and on a repeated publish with no newer census; and passes after a manual census row.
- Each leg: a fixture run whose manifest records the cursor range, the accepts, the rejects with reason codes and the held items.
