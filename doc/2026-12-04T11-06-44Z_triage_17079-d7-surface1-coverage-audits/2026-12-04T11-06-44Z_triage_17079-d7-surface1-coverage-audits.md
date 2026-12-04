# D7 triage — Surface 1 sub-slice 11: the coverage audit pair (#17079)

Issue: #17079 (C2-S4 of #9570), D7 Surface 1 (Muse cron) triage,
sub-slice 11, claimed by lane 0422-H
(https://github.com/developing-today/code/issues/17079#issuecomment-7409617572).
Date: 2026-12-04. Source of truth: `doc/fleet-schedule-registry.md`
as read on main `b03ff9fed204760421a1d95069f2a56ed174c4a6`, per design
D7/D8 in `doc/2026-11-26T07-52-58Z_design_c2_event_pipeline/`
(PR #15450). Prior sub-slices: 1 (small surfaces, PR #19541),
2 (watchdog/probe + spent runonce, PR #19543), 3 (feed-pulse
family, PR #19552), 4 (queue-worker shifts, PR #19553),
5 (disabled/terminal-state class, PR #19556), 6 (new-issue-
creator family, PR #19557), 7 (future runonce, PR #19558),
8 (work-loop coordinators, PR #19560), 9 (pool stewards,
PR #19562), 10 (dated reminders & nudges, PR #19569).
Cumulative D7 progress before this record: 111 rows
dispositioned.

## Scope

This record dispositions one bounded pair in full — the
coverage audits: the daily issue-quality pass and its
weekly deep slice. Both rows are recorded enabled, and
both were re-verified against the live registry on main
before this record was written. The other 56 undispositioned
Surface 1 rows are NOT dispositioned here; they are the
named remainder, woken below.

## The coverage audit pair: keep (2)

D8's keep class: time-based by nature, not noticing events.
The design's own keep table carries the exact precedent —
"pm-invariant-sweeper, stale-run-sweeper: keep — invariant
checks over state, not event noticing". A coverage audit is
precisely that: it measures the state of the whole issue
pool (quality, coverage, labelling) on a calendar cadence
and reports the delta. There is no single external event it
polls for — the pool's state at the cadence instant is the
input, so the event log has no poll to replace (not
convert); the audit's own failure is not the event it
exists for (not to C3); it fills no hook gap (not keep as
backstop); and the audit is live, load-bearing quality
work for the pool today (not retire). Keep is a
disposition, not a change: no job here is altered by this
record.

| id                    | title (as recorded)                                           | cadence                       | state   | disposition | reason                                                                                                                                                                                            |
| --------------------- | ------------------------------------------------------------- | ----------------------------- | ------- | ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `coverage-audit`      | Coverage audit — weekly full + daily delta issue-quality pass | `daily@06:12:00`              | enabled | keep        | Daily delta + weekly full issue-quality pass over the whole pool — an invariant check over accumulated state, run on the calendar; it measures the pool, it does not poll for an event (D8 keep). |
| `coverage-audit-deep` | Coverage audit — deep review slice (Tue/Thu/Sat)              | `weekly@Tue,Thu,Sat-06:12:00` | enabled | keep        | The deep review slice of the same audit, on its Tue/Thu/Sat cadence — state review over the pool, not event noticing (D8 keep).                                                                   |

## Basis and limits

- Dispositions rest on the registry rows, as D7 prescribes.
  This is a triage of the recorded definitions, not a fresh
  live census of the Muse scheduler; a row whose live
  state has drifted from its record is a registry defect
  under the registry's maintenance rule.
- The pair is dispositioned together because the deep slice
  is the same audit at a slower cadence and greater depth;
  splitting the disposition across records would invite the
  two halves of one audit to diverge.

## Remainder and wake

- Surface 1 remainder after this record: 56 rows still need
  a named D8 disposition per job on #17079 (cumulative D7:
  113 of ~169 rows), including `closure-watchdog` and the
  3 disabled rows excluded by sub-slice 5 for want of
  recorded succession. Wake: a later lane claims the
  remainder (or a further bounded class of it) by fresh
  agent-note on #17079 and lands its record the same way.
  Lane 0422-H continues with further bounded classes of
  this remainder in the same run, each under its own claim.
- #17079 stays open: its acceptance also requires the
  Surface 1 remainder and the D8 convert rows
  (`pm-git-sync`, `fleet-feed-collector`, auto-format),
  the latter waking on #17077 (C2-S2) closing, then one
  verified cycle each.

Author: lane 0422-H (delta PRESS, 2026-12-04). Key: 0422-H
