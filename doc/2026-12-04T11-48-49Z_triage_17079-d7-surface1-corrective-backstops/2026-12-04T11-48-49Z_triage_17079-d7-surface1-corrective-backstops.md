# D7 triage — Surface 1 sub-slice 13: the corrective catch-up sweeps (#17079)

Issue: #17079 (C2-S4 of #9570), D7 Surface 1 (Muse cron) triage,
sub-slice 13, claimed by lane 0522-H
(https://github.com/developing-today/code/issues/17079#issuecomment-7410579913).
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
PR #19577). Cumulative D7 progress before this record: 116
rows dispositioned.

## Scope

This record dispositions one bounded class in full — the
corrective catch-up sweeps: the two Surface 1 rows whose
recorded function is to catch what the fleet's primary flow
got wrong or dropped, and correct it. Both rows were
re-verified against the live registry on main before this
record was written (title, cadence and state identical to
the registry snapshot this lane recomputed the remainder
from). The other 51 undispositioned Surface 1 rows are NOT
dispositioned here; they are the named remainder, woken
below.

## The corrective catch-up sweeps: keep as backstop (2)

D8's keep-as-backstop class: a gap filler that stays after
hooks land. The design's own table carries the two head
precedents — `pm-projector-reconcile` (keep as backstop:
"catch-up scan for missed webhooks") and
`queue-coverage-reconcile` (keep as backstop: "proves every
open issue has a task"). Both rows here are that shape over
work state. Sub-slice 2 deliberately left `closure-watchdog`
out of its watchdog/probe class, recording why: it corrects
wrongful issue closures, which is neither a reachability
probe nor decided by its name — so this record makes the
argument its name could not. The watchdog's input is the
primary flow's own error: merges whose automation closes an
issue wrongly. A hook on the close event would fire on the
same wrongful closures and inherit the same misses; the
sweep's value is that it re-derives correctness from
accumulated closure state, independent of how any closure
arrived. That independence from the event path is exactly
the backstop property. `dropped-thread-catcher` is the
same shape over the queue: dropped problems and blocked
claims are, by construction, the items the normal pick
missed — the coverage-proving sweep the design already
keeps as backstop in `queue-coverage-reconcile`. Neither
row's failure is the event it exists for (not to C3);
neither is a poll for one specific event a hook replaces
(not convert — no hook in C2 replaces a check whose input
is the primary flow's own errors); neither is merely
calendar work (not plain keep — their reason to exist is
the primary flow's imperfection); and both are live,
load-bearing corrections today (not retire). Keep as
backstop is a disposition, not a change: no job here is
altered by this record.

| id                       | title (as recorded)                                                       | cadence        | state   | disposition      | reason                                                                                                                                                                                                                                                     |
| ------------------------ | ------------------------------------------------------------------------- | -------------- | ------- | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `closure-watchdog`       | watchdog: reopen issues the bot wrongly closes on merges                  | `interval@15m` | enabled | keep as backstop | A 15m catch-up sweep over closure state, reopening issues the merge automation closed wrongly — it corrects the primary flow's own errors from accumulated state, independent of the event path (D8 keep as backstop, the `pm-projector-reconcile` shape). |
| `dropped-thread-catcher` | Dropped-thread catcher — dropped problems + blocked-claim checks (hourly) | `interval@1h`  | live    | keep as backstop | An hourly coverage sweep catching dropped problems and blocked claims — the items the normal pick missed, by construction a gap filler over queue state (D8 keep as backstop, the `queue-coverage-reconcile` shape).                                       |

## Basis and limits

- Dispositions rest on the registry rows, as D7 prescribes.
  This is a triage of the recorded definitions, not a fresh
  live census of the Muse scheduler; a row whose live
  state has drifted from its record is a registry defect
  under the registry's maintenance rule.
- If the merge automation's wrongful closures are fixed at
  the source and the watchdog records a sustained run of
  empty sweeps, its disposition re-opens toward retire on
  that evidence; nothing here pre-judges that future read.

## Remainder and wake

- Surface 1 remainder after this record: 51 rows still need
  a named D8 disposition per job on #17079 (cumulative D7:
  118 of ~169 rows), including the 3 disabled rows excluded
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
