# D7 triage — Surface 1 sub-slice 10: the dated reminder & nudge family (#17079)

Issue: #17079 (C2-S4 of #9570), D7 Surface 1 (Muse cron) triage,
sub-slice 10, claimed by lane 0422-H
(https://github.com/developing-today/code/issues/17079#issuecomment-7409430757).
Date: 2026-12-04. Source of truth: `doc/fleet-schedule-registry.md`
as read on main `b03ff9fed204760421a1d95069f2a56ed174c4a6`, per design
D7/D8 in `doc/2026-11-26T07-52-58Z_design_c2_event_pipeline/`
(PR #15450). Prior sub-slices: 1 (small surfaces, PR #19541),
2 (watchdog/probe + spent runonce, PR #19543), 3 (feed-pulse
family, PR #19552), 4 (queue-worker shifts, PR #19553),
5 (disabled/terminal-state class, PR #19556), 6 (new-issue-
creator family, PR #19557), 7 (future runonce, PR #19558),
8 (work-loop coordinators, PR #19560), 9 (pool stewards,
PR #19562). Cumulative D7 progress before this record:
105 rows dispositioned.

## Scope

This record dispositions one bounded family in full — the
dated reminders and nudges: rows whose whole content is a
calendar prompt (a setup nudge, a monthly reminder, a dated
wind-down sequence). Every row of the family is recorded
enabled, and every row was re-verified against the live
registry on main before this record was written. The other
58 undispositioned Surface 1 rows are NOT dispositioned
here; they are the named remainder, woken below.

## The dated reminder & nudge family: keep (6)

D8's keep class: time-based by nature, not noticing events.
The design's own keep table carries the precedent —
"pm-digest daily and weekly, quota-weekly-review: calendar —
keep — calendar outputs" — and sub-slice 7 applied the same
logic to the single-instant form (a `runonce` row's instant
is its schedule: keep). These six are the recurring form of
that case. Each fires because the calendar reaches its slot
— a morning and an afternoon nudge for a standing setup, a
weekly account nudge, a monthly rewards reminder, and the
two reminder rows of the ChatGPT Plus student cancel
sequence whose terminal cleanup row sub-slice 7 already
dispositioned keep. None of them polls for an external
event the event log could replace (not convert); no failure
of theirs is the event (not to C3); none backstops a hook
(not keep as backstop); and a reminder that has not finished
its sequence does useful work today (not retire). Keep is
a disposition, not a change: no job here is altered by
this record.

| id                                  | title (as recorded)                                        | cadence                       | state   | disposition | reason                                                                                                                                                                                               |
| ----------------------------------- | ---------------------------------------------------------- | ----------------------------- | ------- | ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `plaid-nudge-am`                    | Plaid setup nudge (morning)                                | `daily@09:37:00`              | enabled | keep        | Morning Plaid setup nudge — a daily calendar reminder advancing a standing setup; the time of day is the trigger, no event is noticed (D8 keep, calendar output).                                    |
| `plaid-nudge-pm`                    | Plaid setup nudge (afternoon)                              | `daily@16:37:00`              | enabled | keep        | The afternoon twin of the morning nudge — same standing setup, second daily calendar slot (D8 keep).                                                                                                 |
| `porkbun-account-nudge`             | Porkbun second account nudge (weekly)                      | `weekly@Mon-09:12:00`         | enabled | keep        | Weekly nudge toward the second Porkbun account — a standing dated reminder; time-based by nature (D8 keep).                                                                                          |
| `amazon-business-10pct-reminder`    | Amazon Business 10% back reminder                          | `monthly@1-09:12:00`          | enabled | keep        | Monthly reminder riding the Amazon Business 10%-back cycle — a calendar output tied to the month, not to any event (D8 keep).                                                                        |
| `chatgpt-student-cancel-final-week` | ChatGPT Plus student cancel reminder (final week, daily)   | `daily@09:12:00`              | enabled | keep        | Daily reminder through the final week of the ChatGPT Plus student cancel sequence — the dated wind-down whose terminal cleanup row sub-slice 7 already kept; the calendar is the schedule (D8 keep). |
| `chatgpt-student-cancel-last-month` | ChatGPT Plus student cancel reminder (last month, 3×/week) | `weekly@Mon,Wed,Fri-09:12:00` | enabled | keep        | The 3×/week reminder through the last month of the same dated cancel sequence — same sequence, same reasoning (D8 keep).                                                                             |

## Basis and limits

- Dispositions rest on the registry rows, as D7 prescribes.
  This is a triage of the recorded definitions, not a fresh
  live census of the Muse scheduler; a row whose live
  state has drifted from its record is a registry defect
  under the registry's maintenance rule.
- The two ChatGPT rows belong to a dated sequence ending
  2027-02-23/24 (per the recorded goal). When the sequence
  completes, the rows join the spent class and are
  re-dispositioned then if still recorded — the same
  treatment sub-slice 7 recorded for its rows.

## Remainder and wake

- Surface 1 remainder after this record: 58 rows still need
  a named D8 disposition per job on #17079 (cumulative D7:
  111 of ~169 rows), including `closure-watchdog` and the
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
