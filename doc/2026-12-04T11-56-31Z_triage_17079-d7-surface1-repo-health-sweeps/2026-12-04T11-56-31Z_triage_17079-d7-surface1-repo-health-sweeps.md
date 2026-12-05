# D7 triage — Surface 1 sub-slice 14: the repo-health maintenance sweeps (#17079)

Issue: #17079 (C2-S4 of #9570), D7 Surface 1 (Muse cron) triage,
sub-slice 14, claimed by lane 0522-H
(https://github.com/developing-today/code/issues/17079#issuecomment-7410752136).
Date: 2026-12-04. Source of truth: `doc/fleet-schedule-registry.md`
as read on main `f489ee09ff1f0782bc8df5eee3787face9fd7d7d`, per design
D7/D8 in `doc/2026-11-26T07-52-58Z_design_c2_event_pipeline/`
(PR #15450). Prior sub-slices: 1 (small surfaces, PR #19541),
2 (watchdog/probe + spent runonce, PR #19543), 3 (feed-pulse
family, PR #19552), 4 (queue-worker shifts, PR #19553),
5 (disabled/terminal-state class, PR #19556), 6 (new-issue-
creator family, PR #19557), 7 (future runonce, PR #19558),
8 (work-loop coordinators, PR #19560), 9 (pool stewards,
PR #19562), 10 (dated reminders & nudges, PR #19569),
11 (coverage audits, PR #19571), 12 (PR review passes,
PR #19577), 13 (corrective catch-up sweeps, PR #19586).
Cumulative D7 progress before this record: 118 rows
dispositioned.

## Scope

This record dispositions one bounded family in full — the
repo-health maintenance sweeps: the six Surface 1 rows that
clean, reconcile and monitor the fleet's repositories and
working state on a cadence. Every row of the family is
recorded enabled, and every row was re-verified against
the live registry on main before this record was written.
The other 45 undispositioned Surface 1 rows are NOT
dispositioned here; they are the named remainder, woken
below.

## The repo-health maintenance sweeps: keep (6)

D8's keep class: time-based by nature, not noticing events.
The design's own keep table carries this family twice over
— "backups, reapers, janitors, scratch sweep, autocommit:
keep — maintenance" and "pm-invariant-sweeper,
stale-run-sweeper: keep — invariant checks over state, not
event noticing". Every row here is one of those two shapes.
The janitors (branch cleanup, clone cleaning, the untracked
-file review) remove or route what accumulated since the
last pass; the reconciliation sweeps (git hygiene, the
stale PR warden, the fleet monitor) compare accumulated
repo and queue state against its invariants and act on the
drift. None of the six polls for one specific event the
event log could replace: a merged branch, an idle build
tree or a stalled PR is not an event to react to but a
condition that only exists as accumulated state at sweep
time, and the sweep's batching is what makes the cleanup
safe and bounded (not convert). No failure of theirs is
the event they exist for (not to C3 — the fleet monitor
tracks and enriches the queue; it is not a reachability
probe); none fills a hook gap (not keep as backstop — they
do not exist to catch a primary flow's errors; contrast
sub-slice 13); and all six are live maintenance the fleet
relies on today (not retire). Keep is a disposition, not a
change: no job here is altered by this record.

| id                       | title (as recorded)                                                                               | cadence          | state   | disposition | reason                                                                                                                                                                                  |
| ------------------------ | ------------------------------------------------------------------------------------------------- | ---------------- | ------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `branch-cleanup-sweep`   | Daily branch cleanup — four repos (delete merged, register unhandled)                             | `daily@07:12:00` | enabled | keep        | A daily janitor over branch state in four repos — deletes what merged, registers what did not; maintenance over accumulated state (D8 keep).                                            |
| `clone-cleaning`         | Clone cleaning — hourly pass over the hatch primaries                                             | `interval@1h`    | enabled | keep        | An hourly janitor pass over the primary clones' working state — maintenance on the clock, not event noticing (D8 keep).                                                                 |
| `git-hygiene-sweep`      | Git hygiene sweep — 4h reconciliation: push finished work, PR orphans, clean idle build artifacts | `interval@4h`    | enabled | keep        | A 4h reconciliation of git state against its invariants — finished work pushed, orphans PR'd, idle artifacts cleaned; an invariant check over state (D8 keep).                          |
| `stale-pr-warden`        | Stale PR warden — merge-ready, stalled, and abandoned PRs across the four repos                   | `daily@10:12:00` | enabled | keep        | A daily sweep over accumulated PR state — merge-ready, stalled and abandoned PRs are conditions at sweep time, not events; the design's own stale-run-sweeper keep precedent (D8 keep). |
| `repo-fleet-monitor`     | Fleet monitor: queue safety net, intake enrichment, in-progress tracker (every 2h)                | `interval@2h`    | enabled | keep        | A 2h monitoring and enrichment pass over accumulated queue state — tracking and intake work on cadence, not a reachability probe and not a poll for one event (D8 keep).                |
| `hatch-untracked-review` | Sandbox files — daily review and safe routing                                                     | `daily@08:12:00` | enabled | keep        | A daily review routing accumulated sandbox files — the design's scratch-sweep keep, verbatim in shape (D8 keep).                                                                        |

## Basis and limits

- Dispositions rest on the registry rows, as D7 prescribes.
  This is a triage of the recorded definitions, not a fresh
  live census of the Muse scheduler; a row whose live
  state has drifted from its record is a registry defect
  under the registry's maintenance rule.

## Remainder and wake

- Surface 1 remainder after this record: 45 rows still need
  a named D8 disposition per job on #17079 (cumulative D7:
  124 of ~169 rows), including the 3 disabled rows excluded
  by sub-slice 5 for want of recorded succession
  (`amazon-business-user-confirmation-watch`,
  `drift-census-daily`, `issue-sweep-devtoday-code`). Wake:
  a later lane claims the remainder (or a further bounded
  class of it) by fresh agent-note on #17079 and lands its
  record the same way.
- #17079 stays open: its acceptance also requires the
  Surface 1 remainder and the D8 convert rows
  (`pm-git-sync`, `fleet-feed-collector`, auto-format),
  the latter waking on #17077 (C2-S2) closing, then one
  verified cycle each.

Author: lane 0522-H (delta PRESS, 2026-12-04). Key: 0522-H
