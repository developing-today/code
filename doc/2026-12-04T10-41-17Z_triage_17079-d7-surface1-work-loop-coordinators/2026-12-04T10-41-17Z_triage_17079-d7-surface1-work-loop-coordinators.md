# D7 triage — Surface 1 sub-slice 8: the work-loop coordinator family (#17079)

Issue: #17079 (C2-S4 of #9570), D7 Surface 1 (Muse cron) triage,
sub-slice 8, claimed by lane 0422-H
(https://github.com/developing-today/code/issues/17079#issuecomment-7409020656).
Date: 2026-12-04. Source of truth: `doc/fleet-schedule-registry.md`
as read on main `b03ff9fed204760421a1d95069f2a56ed174c4a6`, per design
D7/D8 in `doc/2026-11-26T07-52-58Z_design_c2_event_pipeline/`
(PR #15450). Prior sub-slices: 1 (small surfaces, PR #19541),
2 (watchdog/probe + spent runonce, PR #19543), 3 (feed-pulse
family, PR #19552), 4 (queue-worker shifts, PR #19553),
5 (disabled/terminal-state class, PR #19556), 6 (new-issue-
creator family, PR #19557), 7 (future runonce, PR #19558).
Cumulative D7 progress before this record: 96 rows dispositioned.

## Scope

This record dispositions one bounded family in full — the
work-loop coordinators: the four staggered hourly
`agent-work-loop-*` runs and the loop's own hourly
verification row. Every row of the family is recorded
enabled at `interval@1h`, and every row was re-verified
against the live registry on main before this record was
written. The other 68 undispositioned Surface 1 rows are
NOT dispositioned here; they are the named remainder,
woken below.

## The work-loop coordinator family: keep (5)

D8's keep class: time-based by nature, not noticing events.
The design's own keep table carries the direct precedent —
"agents, program-tending, daily ideation workflows: keep —
scheduled work, not event noticing". The four coordinators
are Drew's standing work loop (directive 2026-11-22): four
hourly runs staggered ~15 minutes apart so one is always
checking that work is live and moving. Their trigger is
the clock by design — the product of each run is the pass
itself (count and refill the bench, press stalls, advance
the queue), not the detection of an external event. There
is no poll here for the event log to replace (not convert),
no failure that is the event (not to C3), and no hook gap
they backstop (not keep as backstop). Retire does not fit
either: the loop is the fleet's standing work engine — it
dispatched the lanes that produced this whole triage
series. `work-loop-self-check` is the family's verification
row: an hourly invariant check over the loop's own state,
the design's pm-invariant-sweeper precedent ("invariant
checks over state, not event noticing": keep). Keep is a
disposition, not a change: no job here is altered by this
record.

| id                        | title (as recorded)                                     | cadence       | state   | disposition | reason                                                                                                                                                                                 |
| ------------------------- | ------------------------------------------------------- | ------------- | ------- | ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `agent-work-loop-alpha`   | Agent work loop — alpha DRIVE (hourly :37)              | `interval@1h` | enabled | keep        | The DRIVE pass of the standing work loop: landings first, on its hourly :37 cadence. The cadence is the schedule — scheduled coordination work, not event noticing (D8 keep).          |
| `agent-work-loop-bravo`   | Agent work loop — bravo SUSTAIN (hourly :52)            | `interval@1h` | enabled | keep        | The SUSTAIN pass: queue truth first, hourly :52. Same family, same reasoning — the pass itself is the product (D8 keep).                                                               |
| `agent-work-loop-charlie` | Agent work loop — charlie ADVANCE (hourly :07)          | `interval@1h` | enabled | keep        | The ADVANCE pass: fallback list first, hourly :07. A staggered coordinator of the standing loop (D8 keep).                                                                             |
| `agent-work-loop-delta`   | Agent work loop — delta PRESS (hourly :22)              | `interval@1h` | enabled | keep        | The PRESS pass: stalls and discovery first, hourly :22 — the run under which this record's own lane was dispatched. A staggered coordinator of the standing loop (D8 keep).            |
| `work-loop-self-check`    | Work loop self-check — hourly verification (hourly :47) | `interval@1h` | enabled | keep        | Hourly verification that the work loop itself is live and honest — an invariant check over the loop's own state, run on the clock (D8 keep; the design's invariant-sweeper precedent). |

## Basis and limits

- Dispositions rest on the registry rows, as D7 prescribes
  (the coordinator rows were last reviewed 2026-11-30 per
  the registry). This is a triage of the recorded
  definitions, not a fresh live census of the Muse
  scheduler; a row whose live state has drifted from its
  record is a registry defect under the registry's
  maintenance rule.
- The four coordinators' staggering (~15 minutes apart) is
  load-bearing: it is what makes one run always be checking
  the bench. Any future change to the loop's cadence is a
  change to Drew's standing directive, not a D8 conversion,
  and is out of this record's scope.

## Remainder and wake

- Surface 1 remainder after this record: 68 rows still need
  a named D8 disposition per job on #17079 (cumulative D7:
  101 of ~169 rows), including `closure-watchdog` and the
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
