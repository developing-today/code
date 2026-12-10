# D7 triage — Surface 1 sub-slice 16: the session launcher & design pass family (#17079)

Issue: #17079 (C2-S4 of #9570), D7 Surface 1 (Muse cron) triage,
sub-slice 16, claimed by lane 0622-H
(https://github.com/developing-today/code/issues/17079#issuecomment-7412270775).
Date: 2026-12-04. Source of truth: `doc/fleet-schedule-registry.md`
as read on main `33b1d5963acaed79c1132d7e53b35eab90390a2a`, per design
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
14 (repo-health maintenance sweeps, PR #19590),
15 (calendar readouts & digests, PR #19593). Cumulative
D7 progress before this record: 130 rows dispositioned.

## Scope

This record dispositions one bounded family in full — the
session launchers and design passes: the five Surface 1
rows whose recorded function is to start scheduled
OpenCode work — a daily top-issue session, a daily
improvement rotation, or a design pass over a repo set.
Every row of the family is recorded enabled, and every row
was re-verified against the live registry on main before
this record was written. The other 34 undispositioned
Surface 1 rows are NOT dispositioned here; they are the
named remainder, woken below.

## The session launcher & design pass family: keep (5)

D8's keep class: time-based by nature, not noticing events.
The design's own keep table carries this family in shape —
"agents, program-tending, daily ideation workflows: keep —
scheduled work, not event noticing". These rows are the
fleet's standing rota of agent work: each fires because
its turn on the calendar came, and what it works on is
whatever the rotation finds at that moment — the day's top
issue across the fleet repos, the same restricted to this
repo, a Bolt + Palette improvement pass on the next repo
in rotation, a design pass over the non-code repos or over
this one. The rotation is the design, exactly as in
sub-slice 12's review passes: an event trigger (a session
per filed issue, a design pass per push) would destroy the
bounded, rotating cadence that keeps this work finite and
would change the work itself, not just its trigger (not
convert). No failure of theirs is the event (not to C3);
none fills a hook gap (not keep as backstop); and all five
are the fleet's daily supply of improvement and design
work today (not retire). Keep is a disposition, not a
change: no job here is altered by this record.

| id                              | title (as recorded)                                                                | cadence          | state   | disposition | reason                                                                                                                                                                      |
| ------------------------------- | ---------------------------------------------------------------------------------- | ---------------- | ------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `opencode-daily-top-issue`      | Daily top issue → OpenCode session (rotating fleet repos)                          | `daily@07:12:00` | enabled | keep        | A daily rota entry: one session on the day's top issue across the fleet repos — scheduled work whose subject is chosen at firing time, not an event it polls for (D8 keep). |
| `opencode-daily-top-issue-code` | Daily top issue → OpenCode session (developing-today/code only)                    | `daily@07:12:00` | enabled | keep        | The code-only twin of the same daily rota — one bounded session per day by design; the bound is the point (D8 keep).                                                        |
| `opencode-bolt-palette`         | Bolt + Palette improvement sessions → OpenCode (rotating repos)                    | `daily@08:12:00` | enabled | keep        | A daily improvement rotation across repos — calendar-scheduled agent work, in the design's daily-ideation keep shape (D8 keep).                                             |
| `repo-design-architect`         | Design architect — non-code repos design pass every 12h (register + design issues) | `interval@12h`   | enabled | keep        | A 12h design pass over the non-code repos — a bounded review sweep over accumulated repo state on cadence, not a reaction to any one change (D8 keep).                      |
| `repo-design-architect-code`    | Design architect — code (design pass every 4h)                                     | `interval@4h`    | enabled | keep        | The 4h code-repo form of the same design pass — scheduled design work over accumulated state (D8 keep).                                                                     |

## Basis and limits

- Dispositions rest on the registry rows, as D7 prescribes.
  This is a triage of the recorded definitions, not a fresh
  live census of the Muse scheduler; a row whose live
  state has drifted from its record is a registry defect
  under the registry's maintenance rule.

## Remainder and wake

- Surface 1 remainder after this record: 34 rows still need
  a named D8 disposition per job on #17079 (cumulative D7:
  135 of ~169 rows), including the 3 disabled rows excluded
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

Author: lane 0622-H (delta PRESS, 2026-12-04). Key: 0622-H
