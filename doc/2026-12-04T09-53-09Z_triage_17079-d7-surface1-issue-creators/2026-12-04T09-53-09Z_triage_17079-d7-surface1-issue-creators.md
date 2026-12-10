# D7 triage — Surface 1 sub-slice 6: the new-issue-creator family, enabled pinned rows (#17079)

Issue: #17079 (C2-S4 of #9570), D7 Surface 1 (Muse cron) triage,
sub-slice 6, claimed by lane 0337-E
(https://github.com/developing-today/code/issues/17079#issuecomment-7407948103).
Date: 2026-12-04. Source of truth: `doc/fleet-schedule-registry.md`
as read on main `53b31ea5fe1c0ea2d8b37f75e57ca17503792e44`, per design
D7/D8 in `doc/2026-11-26T07-52-58Z_design_c2_event_pipeline/`
(PR #15450). Prior sub-slices: 1 (small surfaces, PR #19541),
2 (watchdog/probe + spent runonce, PR #19543), 3 (feed-pulse
family, PR #19552), 4 (queue-worker shifts, enabled rows,
PR #19553), 5 (disabled/terminal-state class, PR #19556).
Cumulative D7 progress before this record: 87 rows
dispositioned.

## Scope

This record dispositions one bounded family in full — the 5
enabled, per-repo pinned `new-issue-creator-*` rows — chosen
because the registry's own fields decide them: one family,
one recorded shape (a cadence, an enabled state, and a title
naming the single repo the row is pinned to and its per-run
cap). The family's two disabled generic rows were
dispositioned in sub-slice 5 (PR #19556). The other 77
undispositioned Surface 1 rows are NOT dispositioned here;
they are the named remainder, woken below.

## The enabled new-issue creators: keep (5)

D8's own table decides this family: the design lists the
`daily ideation workflows` as **keep** — "scheduled work,
not event noticing". A new-issue creator is ideation on a
cadence: it reads its pinned repo on schedule and files
improvement issues from what it finds. It does not poll for
a specific external change the event log would capture (it
generates work rather than noticing it), its failure is not
the event it exists to produce, and it is not a gap filler
for a hook. Convert, to C3, and keep-as-backstop therefore
do not fit, and retire does not fit an enabled row carrying
a live ideation function. Keep is a disposition, not a
change: no job here is altered by this record.

| id                              | title (as recorded)                                                                           | cadence        | state   | disposition | reason                                                                                                                                                               |
| ------------------------------- | --------------------------------------------------------------------------------------------- | -------------- | ------- | ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `new-issue-creator-code-a`      | New improvement issues — code Lane A (pinned to developing-today/code, up to 10)              | `interval@30m` | enabled | keep        | Scheduled ideation pinned to one repo — generates improvement issues on cadence; scheduled work, not event noticing (D8 keep, the design's ideation-workflows line). |
| `new-issue-creator-code-b`      | New improvement issues — code Lane B (pinned to developing-today/code, up to 10)              | `interval@30m` | enabled | keep        | Scheduled ideation pinned to one repo — generates improvement issues on cadence; scheduled work, not event noticing (D8 keep, the design's ideation-workflows line). |
| `new-issue-creator-nix`         | New improvement issues — nix (pinned to dezren39/darwin-nix, up to 10)                        | `interval@2h`  | enabled | keep        | Scheduled ideation pinned to one repo — generates improvement issues on cadence; scheduled work, not event noticing (D8 keep, the design's ideation-workflows line). |
| `new-issue-creator-openchamber` | New improvement issues — openchamber (pinned to developing-today-forks/openchamber, up to 10) | `interval@1h`  | enabled | keep        | Scheduled ideation pinned to one repo — generates improvement issues on cadence; scheduled work, not event noticing (D8 keep, the design's ideation-workflows line). |
| `new-issue-creator-opencode`    | New improvement issues — opencode (pinned to developing-today-forks/opencode, up to 10)       | `interval@1h`  | enabled | keep        | Scheduled ideation pinned to one repo — generates improvement issues on cadence; scheduled work, not event noticing (D8 keep, the design's ideation-workflows line). |

## Basis and limits

- Dispositions rest on the registry rows, as D7 prescribes
  (Surface 1 rows' last review: 2026-11-03, with the amendment
  notes recorded in the registry's Verification section). This
  is a triage of the recorded definitions, not a fresh live
  census of the Muse scheduler; a row whose live state has
  drifted from its record is a registry defect under the
  registry's maintenance rule.
- Whether the per-run caps and repo pins still match wanted
  ideation volume is an operator question; this record
  dispositions the recorded definitions, and a row whose
  pinned repo or cap is changed is re-opened by the lane
  that records the change.

## Remainder and wake

- Surface 1 remainder after this record: 77 rows still need
  a named D8 disposition per job on #17079 (cumulative D7:
  92 of ~169 rows), including the 3 disabled rows excluded
  by sub-slice 5 for want of recorded succession. Wake: a
  later lane claims the remainder (or a further bounded
  class of it) by fresh agent-note on #17079 and lands its
  record the same way.
- #17079 stays open: its acceptance also requires the Surface 1
  remainder and the D8 convert rows, the latter waking on
  #17077 closing.

Author: lane 0337-E (alpha DRIVE, 2026-12-04). Key: 0337-E
