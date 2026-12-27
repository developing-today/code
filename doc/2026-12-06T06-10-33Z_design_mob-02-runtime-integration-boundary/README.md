# MOB-02 runtime integration boundary — design note

For: developing-today/code#20414 · Refs: #9469 (MOB-02), #9468 (MOB-01),
#9201 (PM projection design), #15697 (lifecycle policy)
Author: lane 2337-N (agent-note claim on #20414, 2026-12-06)
Status: design and validation only. This note authorizes no
implementation, deployment, telemetry change, remote write, or live
acceptance. Those gates are stated separately in §6.

## 1. Question

The MOB-02 lifecycle policy (`pm-stack/aggregator/src/work-lifecycle-policy.ts`,
#15697), the broker observation adapter
(`pm-stack/aggregator/src/work-lifecycle-broker.ts`,
`adaptQueueSnapshotForLifecycle`, #20395), and the canonical projection
(`pm-stack/aggregator/src/work-projection.ts`, `projectWorkView`) are
merged, but on current main the adapter has no production caller and
`projectWorkView` is called only by tests. Which existing boundary is
the smallest safe place to make a `WorkView` available to an existing
PM Stack consumer, using only authoritative read-only sources?

## 2. Finding: the queue panel is not that boundary (premise correction)

The issue text names the queue panel as the surface the live queue
snapshot feeds. Firsthand read of current main shows two different
"queue" surfaces, and the broker `QueueSnapshot` reaches only one:

- `/queue`, `/frag/queue`, `/api/queue.json` (server.ts) render
  `queueContext()` (server-contexts.ts), which is
  `buildQueueView({ board, pool, items, orchestration, ruling })`
  (queue-view.ts). This projection never consumes the broker
  `QueueSnapshot`: it has GitHub items, the Project pool, and the
  board, but no `fetchedAt`, no broker task rows, and no lease data.
  The adapter's core input — an authoritative broker observation
  time — is **absent** at this boundary. Wiring MOB-02 here would
  require adding a new broker read to the queue page: not the
  smallest boundary, and it would change the queue panel's source
  contract, which this issue forbids.
- The broker `QueueSnapshot` reaches production through exactly one
  existing caller: the per-project page context in server.ts
  (~line 1417, #9921), where `source.queue()` is read when
  `config.id === "id"` and the resulting `queueSnap` is passed into
  the project-page projection alongside the page's `items` map. That
  context already assembles, for the same page render, the GitHub
  items and the Project pool/board the projection needs.

## 3. Decision: the boundary

**The integration boundary is the per-project page context in
`pm-stack/aggregator/src/server.ts` that already reads
`source.queue()` (#9921 Queue & fleet panel), extended additively:**
for each broker task in the snapshot that carries a verified GitHub
join, build one `WorkProjectionInput` via
`adaptQueueSnapshotForLifecycle(snapshot, task.id, base)` and project
it with `projectWorkView`, attaching the resulting `WorkView`s to the
page's existing queue-panel data as an additive, optional field. No
new endpoint, service, database, credential, or write path. The
`/queue` panel and `/api/queue.json` contracts are untouched.

Owned files for the follow-up implementation (and no others):
`pm-stack/aggregator/src/server.ts` (the #9921 context block only),
plus new/extended tests under `pm-stack/aggregator/test/`. The
adapter, policy, and projection modules are consumed as-is.

## 4. Input map — every fact to its authoritative source

Base (`BrokerLifecycleBase`) is assembled in that context from sources
it already reads; the adapter supplies only `broker_observed_at`,
`queue`, and `claim`.

| Projection input                                                      | Source at this boundary                                                                                        | Absent behaviour                                                                                                                                                                                  |
| --------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Work identity `(authority_id, work_id)` + `source_refs`               | `QueueTask.repo` / `QueueTask.issue` join (`queue.ts`), accepted only when `join` is `"dedupe"` or `"payload"` | `join` `"none"` or `"payload-mismatch"` → no `WorkView` is emitted for that task. Identity is never guessed from a title or label.                                                                |
| `github_state`, `github_updated_at`, `github_labels`, `github_author` | The page context's existing `items` map (`GhItem`) for the joined ref                                          | Ref missing from `items` → facets omitted (absent), never synthesized; the view carries them as absent.                                                                                           |
| `project_status`, `project_area`, `project_horizon`                   | The same context's Project pool / board item for the joined ref                                                | Omitted → absent. Explicit null area/horizon stays explicit null (read and empty), per MOB-01.                                                                                                    |
| `broker_observed_at`                                                  | `QueueSnapshot.fetchedAt`, via the adapter only                                                                | Adapter drops all queue evidence when the snapshot is unavailable or `fetchedAt` is not a finite time. Projection time is never substituted.                                                      |
| `queue` (parked / blocked)                                            | `QueueTask.status` in the same snapshot, via the adapter                                                       | Task absent from snapshot → base returned unchanged (no queue/claim facets).                                                                                                                      |
| `claim` (state, worker, lane, lease freshness)                        | `QueueTask.status` / `worker` / `lane` / `leaseUntil` in the same snapshot, via the adapter                    | Adapter sets `session_binding: "unknown"` unconditionally — preserved. Queue data alone never verifies session binding.                                                                           |
| `session`                                                             | **No authoritative session readback source exists in this context — declared absent.**                         | Facet omitted. A claimed row therefore projects at most `claimed_unverified` / binding-unknown, never a verified binding. Supplying a session readback is future work, not part of this boundary. |
| `completion`                                                          | **No designated completion-receipt source exists in this context — declared absent.**                          | Facet omitted. A closed issue or done queue task alone never projects Done (policy rule, unchanged).                                                                                              |
| `generated_at`                                                        | Projection assembly time in the context                                                                        | Used only as the view's `generated_at` and the policy's `now`; never as an observation time for any facet.                                                                                        |

Freshness: staleness bounds are the merged
`LIFECYCLE_STALE_AFTER_MS` (broker/session 5 min, GitHub/Project
15 min). A cached or delayed reprojection preserves the original
`fetchedAt` as `broker_observed_at`, so a stale broker observation
cannot promote work no matter when the page renders.

## 5. Integration contract

- Additive only: the project page's queue-panel data gains an
  optional `workViews: WorkView[]` (schema `pm_work_view/v1`). Absent
  snapshot, unavailable snapshot, or zero joined tasks → field omitted,
  panel renders exactly as today.
- Fail-closed: unavailable/invalid/absent sources remove evidence;
  they never fabricate a column, a claim, or a freshness state.
- Read-only: the wiring performs no broker writes, no GitHub writes,
  no new fetches beyond the `source.queue()` read the context already
  makes.
- One projection per joined task per page assembly; no caching of
  `WorkView`s across assemblies (the snapshot's own caching rules in
  `queue.ts` / #1239 are unchanged).

Failing-first tests (new file
`pm-stack/aggregator/test/work-view-project-context.test.ts`, plus the
existing adapter suite as the regression oracle):

1. `unavailable_snapshot_emits_no_work_views` — snapshot
   `available: false` → no `workViews` field; panel data unchanged.
2. `unjoined_task_emits_no_work_view` — task with `join: "none"` and
   one with `join: "payload-mismatch"` → no view for either.
3. `cached_snapshot_preserves_fetched_at_as_broker_observed_at` —
   reprojection at a later `generated_at` keeps the original
   `fetchedAt`; a broker observation older than five minutes marks
   the claim facet stale and cannot project In Progress.
4. `claimed_task_without_session_readback_is_binding_unknown` —
   claimed task with a live lease → claim fact present,
   `session_binding` not verified, conflict
   `claimed_binding_unknown` surfaced.
5. `closed_issue_without_completion_receipt_never_projects_done`.

Oracle command (from `pm-stack/aggregator/`):
`bun test test/work-view-project-context.test.ts test/work-lifecycle-broker-adapter.test.ts test/work-projection.test.ts`
— the named tests fail before the wiring exists (no production caller
produces a `WorkView` today) and pass after, with the adapter and
projection suites still green.

## 6. Separate gates (none granted by this note or its follow-up)

- **Production enablement**: the wiring lands dark (field emitted
  only inside the existing project-page render); any surface that
  displays `WorkView` columns to users is a separate decision.
- **Deployment**: unchanged aggregator deployment process; this note
  authorizes no deploy.
- **Telemetry**: no new telemetry is specified or authorized.
- **Remote writes**: none specified; the boundary is read-only.
- **Live acceptance**: requires a live snapshot + items read against
  the real broker and a human review of the projected views; not
  claimed here.

## 7. Done check for #20414

- This design note, landed in the code repo under `doc/` and linked
  from #9469.
- A separate, narrowly scoped implementation issue for §3–§5, linked
  to #9469 and to #20414, carrying the owned-files list, the
  failing-first test names, and the §6 gates verbatim.
