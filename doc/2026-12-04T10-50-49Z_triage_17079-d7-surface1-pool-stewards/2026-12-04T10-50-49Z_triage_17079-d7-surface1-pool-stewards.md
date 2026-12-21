# D7 triage — Surface 1 sub-slice 9: the pool steward family (#17079)

Issue: #17079 (C2-S4 of #9570), D7 Surface 1 (Muse cron) triage,
sub-slice 9, claimed by lane 0422-H
(https://github.com/developing-today/code/issues/17079#issuecomment-7409242605).
Date: 2026-12-04. Source of truth: `doc/fleet-schedule-registry.md`
as read on main `b03ff9fed204760421a1d95069f2a56ed174c4a6`, per design
D7/D8 in `doc/2026-11-26T07-52-58Z_design_c2_event_pipeline/`
(PR #15450). Prior sub-slices: 1 (small surfaces, PR #19541),
2 (watchdog/probe + spent runonce, PR #19543), 3 (feed-pulse
family, PR #19552), 4 (queue-worker shifts, PR #19553),
5 (disabled/terminal-state class, PR #19556), 6 (new-issue-
creator family, PR #19557), 7 (future runonce, PR #19558),
8 (work-loop coordinators, PR #19560). Cumulative D7 progress
before this record: 101 rows dispositioned.

## Scope

This record dispositions one bounded family in full — the
pool stewards: the four rows that measure, audit and grade
the fleet's model pools. Every row of the family is recorded
enabled, and every row was re-verified against the live
registry on main before this record was written. The other
64 undispositioned Surface 1 rows are NOT dispositioned
here; they are the named remainder, woken below.

## The pool steward family: keep (4)

D8's keep class: time-based by nature, not noticing events.
The design's own keep table carries the head precedent —
"quota-gatherer and the quota exporters: keep — C4 needs
evenly spaced samples". This family is that pattern at pool
level. The quota steward's hourly balances are a sample
series: burn and reset decisions read the series, and a
series exists only if the clock, not an event, drives the
sampling. The other three are cadence audits and digests
over accumulated state — pool membership and right-sizing,
measured session speeds, reviewer grades — the design's
invariant-check precedent ("invariant checks over state,
not event noticing": keep). None of the four polls for an
external event the event log could replace (not convert);
no failure of theirs is the event (not to C3); none fills
a hook gap (not keep as backstop); and all four are live,
load-bearing parts of the fleet's quota doctrine today
(not retire). Keep is a disposition, not a change: no job
here is altered by this record.

| id                        | title (as recorded)                                                                | cadence          | state   | disposition | reason                                                                                                                                                                                                            |
| ------------------------- | ---------------------------------------------------------------------------------- | ---------------- | ------- | ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `pool-quota-steward`      | Pool quota & config steward — hourly pool balance, change ledger, impact follow-up | `interval@1h`    | enabled | keep        | Hourly pool balance, change ledger and impact follow-up: quota decisions ride on evenly spaced samples (the design's own quota-gatherer keep precedent) — measurement on the clock, not event noticing (D8 keep). |
| `pool-composition-review` | Pool composition review — 12h audit of pool membership and right-sizing            | `interval@12h`   | enabled | keep        | A 12h audit of pool membership and right-sizing — an invariant check over pool state on a cadence; nothing here polls for an event (D8 keep).                                                                     |
| `pool-intelligence`       | Pool intelligence — daily AA monitoring, measured session speeds, add/retire flags | `daily@08:12:00` | enabled | keep        | Daily monitoring digest — measured session speeds and add/remove candidates computed from the day's accumulated samples; a calendar measurement output (D8 keep).                                                 |
| `pool-meta-reviewer`      | Pool meta-reviewer — daily grading of reviewers, steward audit, guideline updates  | `daily@07:12:00` | enabled | keep        | Daily grading of reviewers plus steward audit — scheduled review work over accumulated state, on the clock (D8 keep).                                                                                             |

## Basis and limits

- Dispositions rest on the registry rows, as D7 prescribes.
  This is a triage of the recorded definitions, not a fresh
  live census of the Muse scheduler; a row whose live
  state has drifted from its record is a registry defect
  under the registry's maintenance rule.
- The quota steward's samples feed decisions governed by
  Drew's quota doctrine (measure before and during burns;
  pools burn to ~100% at reset). If that doctrine changes,
  the steward's cadence is revisited under it — that is a
  doctrine change, not a D8 conversion, and out of this
  record's scope.

## Remainder and wake

- Surface 1 remainder after this record: 64 rows still need
  a named D8 disposition per job on #17079 (cumulative D7:
  105 of ~169 rows), including `closure-watchdog` and the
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
