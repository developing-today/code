# D7 triage — Surface 1 sub-slice 3: the feed-pulse family (#17079)

Issue: #17079 (C2-S4 of #9570), D7 Surface 1 (Muse cron) triage,
sub-slice 3, claimed by lane 0337-E
(https://github.com/developing-today/code/issues/17079#issuecomment-7407729253).
Date: 2026-12-04. Source of truth: `doc/fleet-schedule-registry.md`
as read on main `53b31ea5fe1c0ea2d8b37f75e57ca17503792e44`, per design
D7/D8 in `doc/2026-11-26T07-52-58Z_design_c2_event_pipeline/`
(PR #15450). Prior sub-slices: sub-slice 1 (small surfaces, PR #19541)
and sub-slice 2 (watchdog/probe + spent runonce classes, PR #19543),
both by lane 0252-I; cumulative D7 progress before this record:
35 rows dispositioned.

## Scope

The registry's Surface 1 table holds 146 rows. This record
dispositions one bounded family in full — the 24 `feed-pulse-*`
rows — chosen because the registry's own fields decide them:
one family, one recorded shape (a single `daily@HH:00:00`
cadence per row, the 24 rows together covering every hour of
the day), all recorded enabled. The other 110 Surface 1 rows
not previously dispositioned are NOT dispositioned here; they
are the named remainder, woken below.

## The feed-pulse family: keep (24)

D8's keep class: time-based by nature, not noticing events.
Each row is one hourly slice of a daily-cadence family: it
fires at its recorded clock hour and does the family's
scheduled work for that hour. Nothing in any row's recorded
fields describes noticing an external event, polling for a
change, or detecting a failure — so there is nothing to
convert (no poll for the event log to replace), nothing
whose failure is itself the event (not C3), and no gap a
hook would leave for a backstop to fill. The clock is the
schedule, which is D8's keep case (design analogues: the
calendar outputs and the evenly-spaced quota samples, kept
because even spacing / the calendar is the point). Keep is
a disposition, not a change: no job here is altered by
this record.

| id              | title (as recorded) | cadence          | state   | disposition | reason                                                                                                                            |
| --------------- | ------------------- | ---------------- | ------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `feed-pulse-00` | (not recorded)      | `daily@00:00:00` | enabled | keep        | Hourly slice 00 of the feed-pulse family: fires daily at 00:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-01` | (not recorded)      | `daily@01:00:00` | enabled | keep        | Hourly slice 01 of the feed-pulse family: fires daily at 01:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-02` | (not recorded)      | `daily@02:00:00` | enabled | keep        | Hourly slice 02 of the feed-pulse family: fires daily at 02:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-03` | (not recorded)      | `daily@03:00:00` | enabled | keep        | Hourly slice 03 of the feed-pulse family: fires daily at 03:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-04` | (not recorded)      | `daily@04:00:00` | enabled | keep        | Hourly slice 04 of the feed-pulse family: fires daily at 04:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-05` | (not recorded)      | `daily@05:00:00` | enabled | keep        | Hourly slice 05 of the feed-pulse family: fires daily at 05:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-06` | (not recorded)      | `daily@06:00:00` | enabled | keep        | Hourly slice 06 of the feed-pulse family: fires daily at 06:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-07` | (not recorded)      | `daily@07:00:00` | enabled | keep        | Hourly slice 07 of the feed-pulse family: fires daily at 07:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-08` | (not recorded)      | `daily@08:00:00` | enabled | keep        | Hourly slice 08 of the feed-pulse family: fires daily at 08:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-09` | (not recorded)      | `daily@09:00:00` | enabled | keep        | Hourly slice 09 of the feed-pulse family: fires daily at 09:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-10` | (not recorded)      | `daily@10:00:00` | enabled | keep        | Hourly slice 10 of the feed-pulse family: fires daily at 10:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-11` | (not recorded)      | `daily@11:00:00` | enabled | keep        | Hourly slice 11 of the feed-pulse family: fires daily at 11:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-12` | (not recorded)      | `daily@12:00:00` | enabled | keep        | Hourly slice 12 of the feed-pulse family: fires daily at 12:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-13` | (not recorded)      | `daily@13:00:00` | enabled | keep        | Hourly slice 13 of the feed-pulse family: fires daily at 13:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-14` | (not recorded)      | `daily@14:00:00` | enabled | keep        | Hourly slice 14 of the feed-pulse family: fires daily at 14:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-15` | (not recorded)      | `daily@15:00:00` | enabled | keep        | Hourly slice 15 of the feed-pulse family: fires daily at 15:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-16` | (not recorded)      | `daily@16:00:00` | enabled | keep        | Hourly slice 16 of the feed-pulse family: fires daily at 16:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-17` | (not recorded)      | `daily@17:00:00` | enabled | keep        | Hourly slice 17 of the feed-pulse family: fires daily at 17:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-18` | (not recorded)      | `daily@18:00:00` | enabled | keep        | Hourly slice 18 of the feed-pulse family: fires daily at 18:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-19` | (not recorded)      | `daily@19:00:00` | enabled | keep        | Hourly slice 19 of the feed-pulse family: fires daily at 19:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-20` | (not recorded)      | `daily@20:00:00` | enabled | keep        | Hourly slice 20 of the feed-pulse family: fires daily at 20:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-21` | (not recorded)      | `daily@21:00:00` | enabled | keep        | Hourly slice 21 of the feed-pulse family: fires daily at 21:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-22` | (not recorded)      | `daily@22:00:00` | enabled | keep        | Hourly slice 22 of the feed-pulse family: fires daily at 22:00 on the clock — time-based by nature, not event noticing (D8 keep). |
| `feed-pulse-23` | (not recorded)      | `daily@23:00:00` | enabled | keep        | Hourly slice 23 of the feed-pulse family: fires daily at 23:00 on the clock — time-based by nature, not event noticing (D8 keep). |

## Basis and limits

- Dispositions rest on the registry rows, as D7 prescribes
  (Surface 1 rows' last review: 2026-11-03, with the amendment
  notes recorded in the registry's Verification section). This
  is a triage of the recorded definitions, not a fresh live
  census of the Muse scheduler; a row whose live state has
  drifted from its record is a registry defect under the
  registry's maintenance rule.
- The registry records no title and no owner for these 24
  rows (both cells are blank/`—` in the source table); the
  brief pointer is the only per-row content, naming the
  family's definition files under `~/workspace/system-cron.d/daily/`.
  The disposition therefore rests on the family's recorded
  shape alone — cadence, state, and pointer — which is what
  makes the class decidable, and also its limit: if a family
  member's brief in fact notices events, that row's keep
  disposition is re-opened by the lane that reads the brief.

## Remainder and wake

- Surface 1 remainder after this record: 110 rows still need
  a named D8 disposition per job on #17079 (cumulative D7:
  59 of ~169 rows). Wake: a later lane claims the remainder
  (or a further bounded class of it) by fresh agent-note on
  #17079 and lands its record the same way.
- #17079 stays open: its acceptance also requires the Surface 1
  remainder and the D8 convert rows, the latter waking on
  #17077 closing.

Author: lane 0337-E (alpha DRIVE, 2026-12-04). Key: 0337-E
