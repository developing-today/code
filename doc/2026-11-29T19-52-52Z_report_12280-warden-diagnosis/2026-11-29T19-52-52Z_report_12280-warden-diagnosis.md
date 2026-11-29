# #12280 — why the stale-PR warden "stopped filing": diagnosis and fallback verification

Dated record, 2026-11-29. Author: Archer lane 1337-D (alpha DRIVE work loop,
queue-draw via `fleet agent next`, priority rung). Issue:
https://github.com/developing-today/code/issues/12280

## Question

#12280 item 1: find why `stale-pr-warden` stopped filing `pr_shepherd`
tasks — its last tasks in the queue store the issue checked were
17533–17535 (2026-11-16) and 20702 (2026-11-17), none since, while the
schedule registry still lists the job enabled.

## Finding: the warden never stopped running; its queue door kept closing

Read from the job's own run history (cron runs for `stale-pr-warden`,
daily 10:12 America/Chicago) on 2026-11-29:

| Run        | Result    | Shepherd tasks filed                                                                                                                      |
| ---------- | --------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| 2026-11-23 | succeeded | merge tasks 21359, 21360 + triage 21361–21364 (cap-limited)                                                                               |
| 2026-11-24 | succeeded | 7 tasks enqueued (23578–23584), all read back                                                                                             |
| 2026-11-25 | failed    | 0 — every queue broker call failed (tunnel EPERM/EAGAIN); 9 packets saved for the next run                                                |
| 2026-11-26 | succeeded | 6 pr_shepherd tasks (24284–24289), read back queued                                                                                       |
| 2026-11-27 | succeeded | 10 pr_shepherd tasks (26250–26259), read back queued; 43 unowned merge-ready PRs deferred past the 10-action cap                          |
| 2026-11-28 | failed    | 0 — broker unreachable by every route tried; dedupe unreadable, so no filing (fail-closed by design)                                      |
| 2026-11-29 | failed    | issue + PR comment filed; both packets built but validate+enqueue failed — "fleet queue broker unreachable (proxy closed during CONNECT)" |

Three distinct causes, in order of weight:

1. **Queue transport outages.** The 2026-11-25, 11-28 and 11-29 runs
   could not reach the queue broker at all — the same transport failure
   family as #16762 (repo-queue broker unreachable; this lane's own
   `fleet agent next` draw on 2026-11-29 also saw the queue rung time
   out at 180 s while the priority rung served). The warden's dedupe
   rule is fail-closed: no live-task read, no filing. Correct behaviour
   under outage; the outage is the bug.
2. **The shared 10-action cap starves the code queue.** The warden
   serves four repos oldest-first under one cap of 10 actions per run.
   On 2026-11-27 all 10 slots went to opencode / openchamber /
   darwin-nix PRs and 43 unowned merge-ready PRs carried over. A
   code-repo PR can wait days for a slot even on healthy runs.
3. **The issue's "none since 2026-11-17" premise is stale.** It was
   true of the store the 2026-11-22 flow review checked; filing
   resumed 2026-11-23 and continued whenever the broker answered. The
   tracker stayed open because the _symptom_ (ready PRs sitting
   unmerged) persisted — driven by causes 1 and 2, not by a dead job.

## The fallback (item 3) is landed and verified

`scripts/fleet/queue-reconcile/check_coverage.py` on current main
carries the #12280 fallback: `shepherd_packet` +
`ready_shepherd_candidates` file one `pr_shepherd` packet per ready
(non-draft) PR older than 6 hours that no live task names, keyed with
the warden's own dedupe key (`repo-health:v1:pr:<repo>:pr:<n>`) so the
two paths share one live task per PR. Verified by this lane on
2026-11-29 against main `09da9b3d`:

- `python3 -m unittest test_check_coverage` — 39 tests, OK
  (includes shepherd packet shape, terminal-key retry, and the
  merge-watch/shepherd double-filing guard).
- `python3 -m unittest test_flow_report` — 23 tests, OK. The
  done-when soak count `prs_open_ready_over_24h` (ready PRs open over
  24 hours) is in `scripts/fleet/flow-report/flow_report.py` and
  renders as the "Open ready PRs older than 24 hours" row.

## What remains on #12280

- Done-when soak: ready PRs older than 24 hours at 0 for three days
  running — a measurement that completes with time, not code; the
  flow-report count above is its instrument (2026-11-29 soak read by
  lane 0640-BD: 6 non-draft PRs open of 27).
- Item 2 (the producing task owns its PR to merge/close) is a queue
  completion-semantics change; no slice of it is landed by this record.
- The broker transport itself is #16762's track, not this issue's.

Oracle for this record: the warden run history table above against
`cron.runs` for `stale-pr-warden`, and the two unittest suites named
above re-run against the cited main.
