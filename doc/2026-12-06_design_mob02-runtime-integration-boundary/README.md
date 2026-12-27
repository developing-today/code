# MOB-02 live projection integration boundary

**Date:** 2026-12-06  
**Tracking:** [#20414](https://github.com/developing-today/code/issues/20414), under [#9469](https://github.com/developing-today/code/issues/9469) and [#9201](https://github.com/developing-today/code/issues/9201)  
**Baseline:** `origin/main` at `282f04c360335239ee133dfb119bb3c007a0387f`  
**Decision:** Do not call `projectWorkView` from a production request yet. `/program/id` is the existing candidate boundary, but its current read sources do not provide enough authoritative evidence for a safe lifecycle view. No implementation issue is filed from this slice.

## Request and decision

MOB-02's pure lifecycle policy and its `QueueSnapshot` adapter are merged. The adapter preserves `QueueSnapshot.fetchedAt`, maps one broker row's parked, blocked, claimed, and lease state, and keeps `session_binding: "unknown"`. No production path calls either `adaptQueueSnapshotForLifecycle` or `projectWorkView` today.

The narrowest existing consumer candidate is the `config.id === "id"` branch in `pm-stack/aggregator/src/server.ts` for `/program/id`. That request already calls `source.items(...)`, obtains a `QueueSnapshot` through `source.queue()`, and passes the snapshot to `renderProgramProject`. The page's existing queue panel is rendered by `queuePanelHtml` and has its own behavior and tests. The candidate is therefore an existing read-only request/render path, but it is not yet a safe lifecycle consumer: it cannot presently assemble the identity and lifecycle evidence required by `pm_work_view/v1` without guessing or adding unavailable reads.

Do not change the queue panel contract or show a lifecycle column from partial inputs. Keep `/program/id` unchanged until each required evidence source below is available with source observation time and revision. Once that gate is met, the projection should be request-local, use only the matching authoritative reads, preserve explicit absent/error facts, and remain display-only. It must not write queue state, Project fields, issue state, or completion records.

## Current boundary and source-to-fact map

| Fact | Existing authoritative read | What current main supplies | Decision / gap |
| --- | --- | --- | --- |
| Work identity and source refs | `QueueSnapshot.tasks` resolves a task's repo and issue from dedupe/payload; `source.items` and `ProjectPoolItem` use `owner/repo#number` refs. | The queue row has a task ID and a repo/issue locator when its join resolves. Project items have a Project item node ID, not the GitHub repository database ID. `GhItem` has the repo-qualified locator but neither GitHub database ID. | Locator is suitable for a link, not for the stable `(authority_id, work_id)` and `(kind, repository_id, resource_id)` identity contract. No current read provides the immutable GitHub repository/resource IDs needed to bind these facts. Treat identity as unresolved and do not merge by issue number alone. |
| GitHub issue/PR state, labels, author, updated time | `source.items(refs)`; the fleet-feed Project pool can also resolve Project items. | `GhItem` carries state, labels, author, `updatedAt`, and optional Project fields. A ref may be omitted when a source cannot resolve it. | Values exist for resolved refs, but `updatedAt` is the GitHub object's update time, not the time this source was observed. The current item read contract does not carry per-item `observed_at` or a GitHub revision. Do not treat these values as freshness-proven facts. |
| Project status, area, horizon | Project pool in `source.projects()` / resolved `GhItem` fields. | Project single-selects are present on pool items and may be explicitly null. | There is no Project read observation timestamp or revision on the per-item value. Project status is conflict context only; it cannot stand in for queue eligibility or activity. |
| Queue status, claim, lease and source time | `source.queue()` returns `QueueSnapshot`; `adaptQueueSnapshotForLifecycle(snapshot, taskId, base)` consumes a row and uses `fetchedAt`. | `QueueTask` includes task ID, status, worker/lane, lease, attempts, repo/issue join, and progress metadata. `QueueSnapshot.fetchedAt` is the broker read completion time. | This is the one lifecycle facet with a suitable existing adapter. Match the exact task ID and require an available snapshot and valid `fetchedAt`; never refresh it from projection time. The adapter deliberately leaves binding unknown. |
| Eligibility, hard blockers, manual-only, high/prepared, owner assignment, triage | Fleet queue selection/policy read. | `QueueTask` does not expose the full `WorkProjectionInput.queue` contract: eligibility, blocker refs, and the `#9200` high/prepared/owner policy predicates are not available in this `QueueSnapshot` read model. | Missing. Do not infer from labels, a bare priority integer, project status, or a claim. |
| Dispatch directive and effective pressure | Authoritative dispatch/policy read when defined by the governing work-policy owner. | No such read is part of the `/program/id` source contract. Effective pressure is explicitly undefined pending #9200. | Missing or undefined. Leave absent; do not derive from urgency, labels, or rank arithmetic. |
| Session state and task/session binding | Fresh session-adapter readback plus authoritative broker/ledger binding read. | `Source.registry()` supplies durable session records but no verified task binding or current adapter state for this WorkView. The queue adapter sets binding to unknown. | Missing. Preserve unknown. A session record, claim row, shell, label, worker name, or broker progress session ID alone cannot verify the binding. |
| Own issue, linked PRs, open follow-ups | GitHub reads for the exact work ref and its linked PR/follow-up refs. | `source.items(refs)` can return state for requested refs; `/program/id` loads project refs, not a complete authoritative link/timeline set for every queue task. | Partial. Missing refs and omitted timeline relationships remain unknown; do not treat them as closed or absent. |
| Verified terminal completion receipt | Designated completion policy and its verified receipt/reconciliation read. | No receipt reader is exposed by `Source` or `QueueSnapshot`. Queue `done`, GitHub closed/merged, and Project Done are not receipt evidence. | Missing. `Done` must remain unavailable until an authoritative receipt source exists. |
| Source revisions and observation times | Each source's own read/cursor metadata. | `QueueSnapshot` has `fetchedAt`; Project/GitHub `GhItem` values do not carry source observation/revision metadata in this request. `generated_at` is projection time only. | Incomplete. Never use `generated_at`, GitHub `updatedAt`, or Project state as a substitute for source observation time. |

This source map means `/program/id` cannot presently produce a complete, freshness-honest WorkView. The safe result of this design slice is to withhold lifecycle projection from production, not to fabricate a partial column or to create a nominal consumer that cannot satisfy its source contract.

## Conditional integration contract

If the missing authoritative reads become available through existing source providers, the smallest consumer remains the `/program/id` request branch in `pm-stack/aggregator/src/server.ts`, with rendering in `pm-stack/aggregator/src/render-program.ts`. The integration must:

1. Resolve a queue task to exactly one stable work identity and source refs; ambiguous, mismatched, or absent joins yield no lifecycle view.
2. Use the existing `QueueSnapshot` and `adaptQueueSnapshotForLifecycle`; preserve its `fetchedAt` through cached/delayed projection. Missing, unavailable, stale, non-finite, or unrepresentable source times cannot promote work.
3. Supply each other fact only from the named authoritative source and attach that source's revision and observed time. Missing and failed sources remain absent/error; no fallback to generated time, labels, claims, Project status, or queue completion.
4. Supply session binding as verified only after a fresh adapter readback confirms the same broker-bound session and the same work identity. Otherwise retain `unknown` and never show In Progress.
5. Supply completion only from the designated verified terminal receipt. A closed issue, merged PR, Project Done value, or queue `done` state alone never shows Done.
6. Render the projection as a read-only explanation alongside the current page. Preserve `queuePanelHtml` output and existing `/program/id` behavior byte-for-byte when projection inputs are absent or invalid. No write, migration, endpoint, credential, telemetry, or deployment is included.

## Future files and named oracles

No implementation issue is filed because the candidate currently lacks required authoritative inputs. If the read-source gap is resolved without introducing a new service or API, the focused consumer slice should own:

- `pm-stack/aggregator/src/server.ts` — compose the request-local input from the existing source methods;
- `pm-stack/aggregator/src/render-program.ts` — render a separate read-only view without changing `queuePanelHtml`;
- `pm-stack/aggregator/test/program-project-lifecycle.test.ts` — new route/render contract tests.

Changes to `Source`, the live/fixture providers, or queue policy/session/receipt readers should be separately owned by the maintainers of those reads and must precede this consumer. Their exact paths depend on which authoritative source is selected, so this record does not claim them as implementation ownership.

The named failing-first tests for the future consumer are:

- `program_project_lifecycle_omits_projection_when_work_identity_is_not_stable`
- `program_project_lifecycle_fails_closed_when_required_sources_are_missing_or_invalid`
- `program_project_lifecycle_requires_verified_session_binding_for_in_progress`
- `program_project_lifecycle_requires_verified_terminal_receipt_for_done`
- `program_project_lifecycle_preserves_existing_queue_panel_contract`
- `program_project_lifecycle_preserves_cached_queue_observation_time`

Future oracle command:

```sh
cd pm-stack/aggregator && bun test test/program-project-lifecycle.test.ts test/work-lifecycle-broker-adapter.test.ts test/work-projection.test.ts
```

On current main, the adapter oracle already exists as `cached_reprojection_preserves_exact_broker_observation_and_unknown_binding`, `cached_observation_older_than_five_minutes_is_stale_and_cannot_promote_ready`, and `%s_fails_closed_without_generated_time_refresh` in `test/work-lifecycle-broker-adapter.test.ts`. Projection oracles include `in_progress_requires_a_fresh_authoritative_claim`, `unverified_session_binding_is_a_conflict_not_a_live_session`, and `done_requires_verified_terminal_receipt` in `test/work-projection.test.ts`. The route tests listed above are proposed and do not exist yet. They are the failing-first contract for a later consumer slice, not tests claimed as run here.

## Runtime gates and verified when

This design authorizes no implementation, telemetry, schema migration, Project write, queue write, deployment, production enablement, or live acceptance. A consumer issue can be filed after a review confirms that each missing fact has a named, authoritative, read-only source with stable identity, revision, and observation time; session binding and completion receipt semantics must be independently evidenced. Keep any rollout and live acceptance as separate gates.

**Verified when:** a reviewer can trace every WorkView input to an existing authoritative read, verify stable identity and the observation-time behavior against the named tests, and confirm that absent evidence never promotes a column or changes the existing queue panel. The present source inventory fails the first two checks, so production wiring stays deferred. This is a design-only source inspection; no automated tests were run.

## Evidence inspected

- Current main `282f04c360335239ee133dfb119bb3c007a0387f`.
- `pm-stack/aggregator/src/server.ts`: `/program/id` obtains `source.items`, `source.projects`, and `source.queue`; the latter is passed as `queueSnap` to `renderProgramProject`.
- `pm-stack/aggregator/src/render-program.ts`: `queuePanelHtml` owns the existing Queue & fleet panel; it handles unavailable/stale snapshots and renders task rows from the snapshot.
- `pm-stack/aggregator/src/source.ts`: `Source.queue()` is optional and returns `QueueSnapshot | null`; no session-binding or verified-completion-receipt reader exists on this interface.
- `pm-stack/aggregator/src/queue.ts`: `QueueTask` and `QueueSnapshot` fields; `fetchedAt` is the completed broker read's source time.
- `pm-stack/aggregator/src/work-lifecycle-broker.ts`: `adaptQueueSnapshotForLifecycle` maps one row, preserves `fetchedAt`, and leaves session binding unknown.
- `pm-stack/aggregator/src/work-projection.ts`: stable identity/source-ref contract, per-fact freshness/provenance, and required lifecycle input shape.
- `pm-stack/aggregator/src/model.ts`: `GhItem` and `ProjectPoolItem` carry `owner/repo#number` refs but no GitHub repository/resource database IDs; Project item `id` is a Project node ID.
- GitHub readback: #20414 and #9469 are open; #9469 records #20395 merged and routes this boundary decision to #20414. No distinct consumer issue was open or filed by this slice.
