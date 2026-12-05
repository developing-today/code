# D7 triage — Surface 1 sub-slice 12: the PR review pass family (#17079)

Issue: #17079 (C2-S4 of #9570), D7 Surface 1 (Muse cron) triage,
sub-slice 12, claimed by lane 0422-H
(https://github.com/developing-today/code/issues/17079#issuecomment-7409779053).
Date: 2026-12-04. Source of truth: `doc/fleet-schedule-registry.md`
as read on main `b03ff9fed204760421a1d95069f2a56ed174c4a6`, per design
D7/D8 in `doc/2026-11-26T07-52-58Z_design_c2_event_pipeline/`
(PR #15450). Prior sub-slices: 1 (small surfaces, PR #19541),
2 (watchdog/probe + spent runonce, PR #19543), 3 (feed-pulse
family, PR #19552), 4 (queue-worker shifts, PR #19553),
5 (disabled/terminal-state class, PR #19556), 6 (new-issue-
creator family, PR #19557), 7 (future runonce, PR #19558),
8 (work-loop coordinators, PR #19560), 9 (pool stewards,
PR #19562), 10 (dated reminders & nudges, PR #19569),
11 (coverage audits, PR #19571). Cumulative D7 progress
before this record: 113 rows dispositioned.

## Scope

This record dispositions one bounded family in full — the
PR review passes: the two rotating diff-review lanes and
the comment follow-through pass. Every row of the family
is recorded enabled, and every row was re-verified against
the live registry on main before this record was written.
The other 53 undispositioned Surface 1 rows are NOT
dispositioned here; they are the named remainder, woken
below.

## The PR review pass family: keep (3)

D8's keep class: time-based by nature, not noticing events.
These rows need the argument stated plainly, because PRs
do arrive as events. What the rows record is not a poll
for an event: each pass reviews the state accumulated
since the last pass — every diff landed in the window, in
bounded batches (Lane B's recorded design is an offset
rotation with a per-run cap of 15), and every validated
comment still unaddressed. The batching is the design: the
review's value is the bounded, rotating sweep that
provably covers the whole window over successive passes,
not an instant reaction to any one push. D8's convert
class replaces a poll with a hook carrying the same work;
a per-push hook would destroy the rotation and the cap
that make this work a sweep, and would change the work
itself, not just its trigger. The pattern is the one this
series has kept throughout — sub-slice 4's queue-worker
shifts process accumulated queue state on cadence (keep),
and the design keeps invariant checks over state on the
same reasoning. No failure of these rows is the event they
exist for (not to C3); they backstop no hook (not keep as
backstop); and they are the fleet's standing review loop,
doing validated work today (not retire). Keep is a
disposition, not a change: no job here is altered by this
record.

| id                  | title (as recorded)                                                                                                                  | cadence       | state   | disposition | reason                                                                                                                                                                              |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------ | ------------- | ------- | ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `pr-diff-review`    | PR commit/diff review → issues from findings + review-loop Stage B live verdicts on epic #2055 PRs (up to 15 reviewed / 10 filed)    | `interval@2h` | enabled | keep        | A 2h review pass over the diffs landed in the window, filing issues from validated findings — a bounded state-review sweep on cadence, not a poll for one specific event (D8 keep). |
| `pr-diff-review-b`  | PR commit/diff review — Lane B (offset rotation, up to 15 reviewed / 10 filed) + review-loop Stage B live verdicts on epic #2055 PRs | `interval@2h` | enabled | keep        | Lane B of the same sweep on offset rotation (up to 15 reviewed per run) — the rotation and the per-run cap are the recorded design; a batched state review (D8 keep).               |
| `pr-comment-review` | PR comment review → issues for unaddressed validated findings (every 4h)                                                             | `interval@4h` | enabled | keep        | A 4h pass turning unaddressed validated PR comments into issues — review-loop follow-through over accumulated state, on cadence (D8 keep).                                          |

## Basis and limits

- Dispositions rest on the registry rows, as D7 prescribes.
  This is a triage of the recorded definitions, not a fresh
  live census of the Muse scheduler; a row whose live
  state has drifted from its record is a registry defect
  under the registry's maintenance rule.
- This record decides the recorded cadence design only.
  Whether review coverage should ALSO react to individual
  pushes is a review-loop design question for its own
  issue; nothing here pre-judges it, and a future decision
  to add a hook re-opens this disposition for the affected
  row.

## Remainder and wake

- Surface 1 remainder after this record: 53 rows still need
  a named D8 disposition per job on #17079 (cumulative D7:
  116 of ~169 rows), including `closure-watchdog` and the
  3 disabled rows excluded by sub-slice 5 for want of
  recorded succession. Wake: a later lane claims the
  remainder (or a further bounded class of it) by fresh
  agent-note on #17079 and lands its record the same way.
- #17079 stays open: its acceptance also requires the
  Surface 1 remainder and the D8 convert rows
  (`pm-git-sync`, `fleet-feed-collector`, auto-format),
  the latter waking on #17077 (C2-S2) closing, then one
  verified cycle each.

Author: lane 0422-H (delta PRESS, 2026-12-04). Key: 0422-H
