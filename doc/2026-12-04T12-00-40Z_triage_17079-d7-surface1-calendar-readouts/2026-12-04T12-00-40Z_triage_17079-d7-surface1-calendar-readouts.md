# D7 triage — Surface 1 sub-slice 15: the calendar readout & digest family (#17079)

Issue: #17079 (C2-S4 of #9570), D7 Surface 1 (Muse cron) triage,
sub-slice 15, claimed by lane 0522-H
(https://github.com/developing-today/code/issues/17079#issuecomment-7410838622).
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
PR #19577), 13 (corrective catch-up sweeps, PR #19586),
14 (repo-health maintenance sweeps, PR #19590). Cumulative
D7 progress before this record: 124 rows dispositioned.

## Scope

This record dispositions one bounded family in full — the
calendar readouts and digests: the six Surface 1 rows whose
recorded function is a scheduled summary, readout or
planning output produced for a person at a set time of day
or week. Every row of the family is recorded enabled, and
every row was re-verified against the live registry on
main before this record was written. The other 39
undispositioned Surface 1 rows are NOT dispositioned here;
they are the named remainder, woken below.

## The calendar readout & digest family: keep (6)

D8's keep class: time-based by nature, not noticing events.
The design's own keep table carries this family directly —
"pm-digest daily and weekly, quota-weekly-review: keep —
calendar outputs" and "agents, program-tending, daily
ideation workflows: keep — scheduled work, not event
noticing". Every row here is one of those two shapes. A
morning readout, a daily mail summary and a token check-in
are worth producing because the day turned, not because
anything happened; the weekly token review and the
late-night priority pick are the same output on a weekly
and a daily planning cadence; program-tending is named in
the design's keep table verbatim. None of the six polls
for a specific event the event log could replace — their
inputs are whatever accumulated by the appointed time, and
an event trigger would change the output's meaning, not
just its timing (not convert). No failure of theirs is the
event (not to C3); none fills a hook gap (not keep as
backstop); and all six are live, read daily by the fleet's
operator (not retire). Keep is a disposition, not a change:
no job here is altered by this record.

| id                            | title (as recorded)                                                     | cadence               | state   | disposition | reason                                                                                                                               |
| ----------------------------- | ----------------------------------------------------------------------- | --------------------- | ------- | ----------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| `morning-day-start-readout`   | Morning day-start readout                                               | `daily@06:12:00`      | enabled | keep        | A calendar output: the day-start readout exists because the morning arrived — the design's pm-digest keep precedent (D8 keep).       |
| `daily-gmail-summary`         | Daily Gmail summary                                                     | `daily@06:12:00`      | enabled | keep        | A daily digest of whatever mail accumulated by the appointed time — a calendar output, not a poll for one message (D8 keep).         |
| `daily-token-usage-checkin`   | Daily token usage check-in                                              | `daily@09:12:00`      | enabled | keep        | A daily usage check-in computed from the day's accumulated samples — a calendar measurement output (D8 keep).                        |
| `weekly-token-usage-review`   | Weekly token usage review                                               | `weekly@Sat-09:12:00` | enabled | keep        | The weekly form of the same review — named in the design's keep table in shape (quota-weekly-review: calendar output) (D8 keep).     |
| `late-night-shift-priorities` | Late night shift: pick tonight's priorities                             | `daily@17:12:00`      | enabled | keep        | A daily planning output: tonight's priorities are picked because the evening arrived — scheduled work, not event noticing (D8 keep). |
| `program-tending`             | Program tending — daily roadmaps, epics, projects, stalled PR check-ins | `daily@09:12:00`      | enabled | keep        | Named verbatim in the design's keep table ("agents, program-tending, daily ideation workflows: keep — scheduled work") (D8 keep).    |

## Basis and limits

- Dispositions rest on the registry rows, as D7 prescribes.
  This is a triage of the recorded definitions, not a fresh
  live census of the Muse scheduler; a row whose live
  state has drifted from its record is a registry defect
  under the registry's maintenance rule.

## Remainder and wake

- Surface 1 remainder after this record: 39 rows still need
  a named D8 disposition per job on #17079 (cumulative D7:
  130 of ~169 rows), including the 3 disabled rows excluded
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
