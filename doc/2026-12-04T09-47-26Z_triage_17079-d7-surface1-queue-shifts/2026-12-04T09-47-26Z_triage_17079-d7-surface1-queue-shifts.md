# D7 triage — Surface 1 sub-slice 4: the queue-worker shift family, enabled rows (#17079)

Issue: #17079 (C2-S4 of #9570), D7 Surface 1 (Muse cron) triage,
sub-slice 4, claimed by lane 0337-E
(https://github.com/developing-today/code/issues/17079#issuecomment-7407819272).
Date: 2026-12-04. Source of truth: `doc/fleet-schedule-registry.md`
as read on main `53b31ea5fe1c0ea2d8b37f75e57ca17503792e44`, per design
D7/D8 in `doc/2026-11-26T07-52-58Z_design_c2_event_pipeline/`
(PR #15450). Prior sub-slices: 1 (small surfaces, PR #19541),
2 (watchdog/probe + spent runonce, PR #19543), 3 (feed-pulse
family, PR #19552). Cumulative D7 progress before this record:
59 rows dispositioned.

## Scope

This record dispositions one bounded family in full — the 20
enabled `repo-queue-worker-shift*` rows — chosen because the
registry's own fields decide them: one family, one recorded
shape (a 40-minute shift cadence, an enabled state, and a
title that names the shift's pilot and bundle size). The two
disabled B rows of the family (`repo-queue-worker-shift-nix-b`,
`repo-queue-worker-shift-opencode-b`) are NOT dispositioned
here: their recorded state differs, and they belong to the
disabled-state class. The other 90 undispositioned Surface 1
rows are NOT dispositioned here either; they are the named
remainder, woken below.

## The enabled queue-worker shifts: keep (20)

D8's keep class covers scheduled work, not event noticing —
the design's own table keeps the `agents` workflows on
exactly that ground. A queue-worker shift is the fleet's
dispatch mechanism itself: on its cadence it takes a bounded
bundle of already-queued work and works it. It does not poll
an external source for changes the event log would capture
(the queue it draws from is the work queue, not an event
source), its failure is not the signal it exists to produce,
and no hook replacement exists for a work shift — a hook
raises tasks; something must still sit shifts to work them.
Convert, to C3, and keep-as-backstop therefore do not fit
any row of this family, and retire does not fit an enabled
shift carrying the pilot it names. Keep is a disposition,
not a change: no job here is altered by this record.

| id                                      | title (as recorded)                                                | cadence        | state   | disposition | reason                                                                                                                                                                                    |
| --------------------------------------- | ------------------------------------------------------------------ | -------------- | ------- | ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `repo-queue-worker-shift`               | Repo queue worker shift A — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-b`             | Repo queue worker shift B — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-c`             | Repo queue worker shift C — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-d`             | Repo queue worker shift D — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-e`             | Repo queue worker shift E — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-f`             | Repo queue worker shift F — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-g`             | Repo queue worker shift G — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-h`             | Repo queue worker shift H — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-i`             | Repo queue worker shift I — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-j`             | Repo queue worker shift J — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-k`             | Repo queue worker shift K — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-l`             | Repo queue worker shift L — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-m`             | Repo queue worker shift M — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-n`             | Repo queue worker shift N — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-o`             | Repo queue worker shift O — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-p`             | Repo queue worker shift P — code pilot (bundle of up to 20)        | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-nix`           | Repo queue worker shift A — nix pilot (bundle of up to 20)         | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-openchamber`   | Repo queue worker shift A — openchamber pilot (bundle of up to 20) | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-openchamber-b` | Repo queue worker shift B — openchamber pilot (bundle of up to 20) | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |
| `repo-queue-worker-shift-opencode`      | Repo queue worker shift A — opencode pilot (bundle of up to 20)    | `interval@40m` | enabled | keep        | Queue-worker shift — scheduled work session that works a bounded bundle from the work queue; the dispatch mechanism itself, not event noticing (D8 keep, the design's `agents` analogue). |

## Basis and limits

- Dispositions rest on the registry rows, as D7 prescribes
  (Surface 1 rows' last review: 2026-11-03, with the amendment
  notes recorded in the registry's Verification section). This
  is a triage of the recorded definitions, not a fresh live
  census of the Muse scheduler; a row whose live state has
  drifted from its record is a registry defect under the
  registry's maintenance rule.
- The family's recorded titles name three pilots (code, nix,
  openchamber, opencode) at different letter depths — code
  runs shifts A–P, openchamber A–B, nix and opencode A only
  among enabled rows. Whether that depth matches today's
  wanted capacity is an operator question; this record
  dispositions the recorded definitions, and a shift whose
  pilot has ended is re-opened by the lane that establishes
  that.

## Remainder and wake

- Surface 1 remainder after this record: 90 rows still need
  a named D8 disposition per job on #17079 (cumulative D7:
  79 of ~169 rows). Wake: a later lane claims the remainder
  (or a further bounded class of it) by fresh agent-note on
  #17079 and lands its record the same way.
- #17079 stays open: its acceptance also requires the Surface 1
  remainder and the D8 convert rows, the latter waking on
  #17077 closing.

Author: lane 0337-E (alpha DRIVE, 2026-12-04). Key: 0337-E
