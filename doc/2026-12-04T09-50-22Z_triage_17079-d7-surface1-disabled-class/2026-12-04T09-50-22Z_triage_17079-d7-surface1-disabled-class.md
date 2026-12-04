# D7 triage — Surface 1 sub-slice 5: the disabled/terminal-state class with recorded succession (#17079)

Issue: #17079 (C2-S4 of #9570), D7 Surface 1 (Muse cron) triage,
sub-slice 5, claimed by lane 0337-E
(https://github.com/developing-today/code/issues/17079#issuecomment-7407884514).
Date: 2026-12-04. Source of truth: `doc/fleet-schedule-registry.md`
as read on main `53b31ea5fe1c0ea2d8b37f75e57ca17503792e44`, per design
D7/D8 in `doc/2026-11-26T07-52-58Z_design_c2_event_pipeline/`
(PR #15450). Prior sub-slices: 1 (small surfaces, PR #19541),
2 (watchdog/probe + spent runonce, PR #19543), 3 (feed-pulse
family, PR #19552), 4 (queue-worker shifts, enabled rows,
PR #19553). Cumulative D7 progress before this record: 79 rows
dispositioned.

## Scope

This record dispositions one bounded class in full — the 8
Surface 1 rows whose recorded state is `disabled` or `retired`
AND whose record itself supplies the succession (a named
successor, a verified absence from the live surface, or an
enabled sibling carrying the same function). Three disabled
rows are deliberately NOT dispositioned here —
`amazon-business-user-confirmation-watch`, `drift-census-daily`,
and `issue-sweep-devtoday-code`: their records show the
disabled state but no succession decidable from the record,
so they stay in the remainder for a lane with live evidence.
The other 82 undispositioned Surface 1 rows are likewise
NOT dispositioned here; they are the named remainder, woken
below.

## The disabled/terminal-state class: retire (8)

D8's retire class: does nothing useful today. Every row
below is recorded disabled or retired, so on the recorded
facts none of them fires at all — and in each case the
record also shows the function is not lost: it is carried
by a named successor, was verified absent from the live
surface outright, or is carried by an enabled sibling row.
Retire here is a disposition of the recorded definition,
not an action on any live scheduler; removing a retired
definition from a live surface is operator work that
follows the disposition, in the same pass as any registry
correction it implies (registry maintenance rule). If a
live read shows one of these rows re-enabled and firing,
this disposition lapses for that row.

| id                                   | title (as recorded)                                                           | cadence        | state    | disposition | reason                                                                                                                                                                                                                                                                                                                                             |
| ------------------------------------ | ----------------------------------------------------------------------------- | -------------- | -------- | ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `fleet-work-loop-hourly`             | Hourly fleet work loop check (xaltha)                                         | `interval@1h`  | retired  | retired     | Recorded state is already `retired`, and the registry's Verification section records why: the job is absent from the live scheduler, superseded by the four `agent-work-loop-*` coordinators on 2026-11-26. The disposition confirms the recorded terminal state.                                                                                  |
| `openchamber-dispatcher`             | OpenChamber dispatcher — launch sessions for queued issues every 30 min       | `interval@15m` | disabled | retire      | Recorded disabled. The 2026-11-26 re-review for #15339 (verification record `doc/2026-11-26T07-44-48Z_verification_15339-conductor-gating/`) read the live scheduler firsthand: this job is absent from it and its definition files are absent from the seat's projections. A definition verified absent from the live surface does nothing today. |
| `openchamber-babysitter`             | OpenChamber babysitter — session rounds every 20 min                          | `interval@20m` | disabled | retire      | Recorded disabled; same #15339 verification as the dispatcher row: absent from the live scheduler, definition files absent. Does nothing today.                                                                                                                                                                                                    |
| `openchamber-conductor`              | OpenChamber conductor — merged session sweep + dispatch every 20 min          | `interval@20m` | disabled | retire      | Recorded disabled; same #15339 verification as the dispatcher row: absent from the live scheduler, definition files absent. Does nothing today.                                                                                                                                                                                                    |
| `new-issue-creator`                  | New improvement issues (hourly, up to 10, one repo per run)                   | `interval@30m` | disabled | retire      | Recorded disabled. The unpinned generic creator ("one repo per run") is superseded in the record by the five pinned per-repo creators (`new-issue-creator-code-a`, `-code-b`, `-nix`, `-openchamber`, `-opencode`), all recorded enabled. The generic form does nothing today and its function is carried by the pinned family.                    |
| `new-issue-creator-b`                | New improvement issues — Lane B (offset rotation, up to 10, one repo per run) | `interval@30m` | disabled | retire      | Recorded disabled. Lane B of the same superseded unpinned generic creator; the pinned per-repo creators carry the function. Does nothing today.                                                                                                                                                                                                    |
| `repo-queue-worker-shift-nix-b`      | Repo queue worker shift B — nix pilot (bundle of up to 20)                    | `interval@40m` | disabled | retire      | Recorded disabled. The B shift of the nix pilot; the A shift (`repo-queue-worker-shift-nix`) is recorded enabled and carries the pilot (sub-slice 4, PR #19553). A disabled duplicate shift does nothing today.                                                                                                                                    |
| `repo-queue-worker-shift-opencode-b` | Repo queue worker shift B — opencode pilot (bundle of up to 20)               | `interval@40m` | disabled | retire      | Recorded disabled. The B shift of the opencode pilot; the A shift (`repo-queue-worker-shift-opencode`) is recorded enabled and carries the pilot (sub-slice 4, PR #19553). A disabled duplicate shift does nothing today.                                                                                                                          |

## Basis and limits

- Dispositions rest on the registry rows and the registry's
  own Verification-section amendment notes, as D7 prescribes
  (Surface 1 rows' last review: 2026-11-03, except the
  OpenChamber trio re-reviewed 2026-11-26 and the
  `fleet-work-loop-hourly` state correction of the same
  pass). This is a triage of the recorded definitions, not
  a fresh live census of the Muse scheduler; a row whose
  live state has drifted from its record is a registry
  defect under the registry's maintenance rule.
- A disabled state can be a deliberate pause rather than an
  ending. That is exactly why this class requires recorded
  succession in addition to the disabled state, and why the
  three disabled rows without it are excluded above: for
  the 8 rows here, the record shows the work living
  elsewhere (or the job verified gone), so the pause reading
  has nothing left to protect.

## Remainder and wake

- Surface 1 remainder after this record: 82 rows still need
  a named D8 disposition per job on #17079 (cumulative D7:
  87 of ~169 rows), including the 3 excluded disabled rows
  named in Scope. Wake: a later lane claims the remainder
  (or a further bounded class of it) by fresh agent-note on
  #17079 and lands its record the same way.
- #17079 stays open: its acceptance also requires the Surface 1
  remainder and the D8 convert rows, the latter waking on
  #17077 closing.

Author: lane 0337-E (alpha DRIVE, 2026-12-04). Key: 0337-E
