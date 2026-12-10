# D7 triage — small out-of-repo surfaces: OpenChamber, launchd, Codex (#17079, sub-slice 1)

Issue: #17079 (C2-S4 of #9570), D7 slice claimed by lane 0252-I
(agent-note claim https://github.com/developing-today/code/issues/17079#issuecomment-7406644045).
Date: 2026-12-04. Source of truth: `doc/fleet-schedule-registry.md`
as read on main `aad61bae677e15b2740db1def3b17f170b76ee1c` (313,338 bytes),
per design D7 in `doc/2026-11-26T07-52-58Z_design_c2_event_pipeline/`
(PR #15450): the registry's rows are the source of truth for these
out-of-repo definitions, and their triage uses the D8 dispositions.

## Scope of this sub-slice

This record dispositions the three small D7 surfaces in full:
Surface 2a OpenChamber scheduledTasks (16), Surface 5 Mac launchd
jobs (3), and Surface 8 Codex desktop scheduled tasks (4) —
23 jobs, each with a named D8 disposition and a reason.
Surface 1 (Muse cron, 131 jobs at the 2026-11-03 full count plus
amendment rows since) is NOT dispositioned here; it is the named
remainder of the D7 slice, woken below. The D8 convert rows on
#17079 (`pm-git-sync`, `fleet-feed-collector`, auto-format workflow)
are not in this record either: they stay blocked on #17077
(C2-S2 verified for one cycle). The retire row (hosted-worker
ingestion sweep) already landed in PR #17115 and is verified.

Dispositions (design §4 D8): **keep** (time-based by nature, not
noticing events); **keep as backstop** (a gap filler that stays
after hooks land); **to C3** (failure is the event); **convert**
(replace with a hook, then retire after one verified cycle);
**retire** (does nothing useful today).

## Verdict in one paragraph

All 23 jobs disposition **keep**. None of them notices repo
events: the OpenChamber and Codex lanes poll the fleet _task
queue_ — the claim path itself, which design D5 routes drained
event items through ("drained items become ordinary queue tasks";
C2 "adds no dispatcher, no ranking and no claim path") — and the
launchd jobs are calendar maintenance. The convert class covers
jobs that poll for events the event log already records (the D8
examples poll for pushes and feed items); a queue lane's poll is
downstream of the log by design, so there is nothing to convert
it _to_. No row is a failure or reachability check (to C3), no
row is a gap filler behind a hook replacement (keep as backstop),
and no row is recorded inert or useless in the registry (retire):
every row below is recorded enabled/active with a current role.

## Surface 2a — OpenChamber scheduledTasks (16, all keep)

| id                                     | name                                    | cadence         | disposition | reason                                                                                                                                                                                   |
| -------------------------------------- | --------------------------------------- | --------------- | ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `3fe37e8a-c61b-419c-9e97-769ecd264d5d` | Queue lane (scheduled) - opencode       | `*/40 * * * *`  | keep        | Scheduled queue-lane capacity: polls the fleet task queue on a timer and runs what the normal pick assigns. Scheduled work, not event noticing (D8 keep class: agents / scheduled work). |
| `46984602-51a3-438c-b3a5-f2857811adb1` | Queue lane (scheduled) - openchamber    | `*/40 * * * *`  | keep        | Scheduled queue-lane capacity: polls the fleet task queue on a timer and runs what the normal pick assigns. Scheduled work, not event noticing (D8 keep class: agents / scheduled work). |
| `8d133595-c60c-4dcb-8e82-59b7d0ac9b5a` | Queue lane (scheduled) - nix            | `*/40 * * * *`  | keep        | Scheduled queue-lane capacity: polls the fleet task queue on a timer and runs what the normal pick assigns. Scheduled work, not event noticing (D8 keep class: agents / scheduled work). |
| `8ac61616-3815-4e7b-b33d-840a3829154a` | Queue lane (scheduled) - code           | `*/40 * * * *`  | keep        | Scheduled queue-lane capacity: polls the fleet task queue on a timer and runs what the normal pick assigns. Scheduled work, not event noticing (D8 keep class: agents / scheduled work). |
| `9aca43b4-5439-4939-9f71-323f5d32521b` | Queue lane (scheduled) - code           | `20,40 * * * *` | keep        | Scheduled queue-lane capacity: polls the fleet task queue on a timer and runs what the normal pick assigns. Scheduled work, not event noticing (D8 keep class: agents / scheduled work). |
| `c29174f1-48e0-4b13-b4ff-9b73ab67e9ab` | Queue lane (scheduled) - code           | `*/40 * * * *`  | keep        | Scheduled queue-lane capacity: polls the fleet task queue on a timer and runs what the normal pick assigns. Scheduled work, not event noticing (D8 keep class: agents / scheduled work). |
| `262eb403-3347-4a7c-ba6b-e7bc263ca853` | Queue lane (scheduled) - code           | `*/40 * * * *`  | keep        | Scheduled queue-lane capacity: polls the fleet task queue on a timer and runs what the normal pick assigns. Scheduled work, not event noticing (D8 keep class: agents / scheduled work). |
| `335a5d1f-bfc1-4831-99ea-850c8939a727` | Queue lane (scheduled) - code           | `*/40 * * * *`  | keep        | Scheduled queue-lane capacity: polls the fleet task queue on a timer and runs what the normal pick assigns. Scheduled work, not event noticing (D8 keep class: agents / scheduled work). |
| `7b47536b-c162-444c-be8a-3a9538cc4cb5` | Queue lane (scheduled) - code           | `*/40 * * * *`  | keep        | Scheduled queue-lane capacity: polls the fleet task queue on a timer and runs what the normal pick assigns. Scheduled work, not event noticing (D8 keep class: agents / scheduled work). |
| `1a180ae5-384f-4e71-8d77-08f7b1652c75` | Queue lane (scheduled) - code           | `*/40 * * * *`  | keep        | Scheduled queue-lane capacity: polls the fleet task queue on a timer and runs what the normal pick assigns. Scheduled work, not event noticing (D8 keep class: agents / scheduled work). |
| `02cafe76-eafd-4d0b-aaa6-2b7a737d68dc` | Queue lane (scheduled) - code           | `*/40 * * * *`  | keep        | Scheduled queue-lane capacity: polls the fleet task queue on a timer and runs what the normal pick assigns. Scheduled work, not event noticing (D8 keep class: agents / scheduled work). |
| `bf419306-c4ef-470f-a553-beabf93239de` | Queue lane (scheduled) - code           | `*/40 * * * *`  | keep        | Scheduled queue-lane capacity: polls the fleet task queue on a timer and runs what the normal pick assigns. Scheduled work, not event noticing (D8 keep class: agents / scheduled work). |
| `ec118cad-0fd3-4652-91c4-27432f2f2efd` | Queue lane (scheduled) - code           | `*/40 * * * *`  | keep        | Scheduled queue-lane capacity: polls the fleet task queue on a timer and runs what the normal pick assigns. Scheduled work, not event noticing (D8 keep class: agents / scheduled work). |
| `c8b9355e-319a-4640-8096-7ad19480d151` | Queue lane (scheduled) - code           | `*/40 * * * *`  | keep        | Scheduled queue-lane capacity: polls the fleet task queue on a timer and runs what the normal pick assigns. Scheduled work, not event noticing (D8 keep class: agents / scheduled work). |
| `aea12c82-c5af-4e5a-9b66-f8e360f87177` | Queue lane (scheduled) - code           | `*/40 * * * *`  | keep        | Scheduled queue-lane capacity: polls the fleet task queue on a timer and runs what the normal pick assigns. Scheduled work, not event noticing (D8 keep class: agents / scheduled work). |
| `f1b4a33b-14d5-4a69-9ad6-d221e42e3ac9` | Opencode lane claimant/executor - #3026 | `*/10 * * * *`  | keep        | Drives the #3026 execution-lane system (`opencode-route` / `workhorse`); the claim/execution driver itself, not an event noticer.                                                        |

## Surface 5 — Mac launchd jobs (3, all keep)

| job                                         | cadence                             | runs                                                                                           | disposition | reason                                                                                                                                           |
| ------------------------------------------- | ----------------------------------- | ---------------------------------------------------------------------------------------------- | ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `launchd.daemons.git-maintenance`           | `StartCalendarInterval` daily 03:30 | `git for-each-repo --keep-going --config=maintenance.repo maintenance run --schedule=daily`    | keep        | Repository maintenance on a calendar interval (D8 keep class: backups, reapers, janitors, maintenance). Time-based by nature; notices no events. |
| `launchd.user.agents.opencode-prune-report` | `StartCalendarInterval` daily 04:15 | dry-run report of both opencode pruners; log `~/Library/Logs/opencode-prune-report.log`        | keep        | Daily dry-run report — a calendar output about pruner state, not an event noticer and not a reachability check.                                  |
| `launchd.user.agents.opencode-tmp-guard`    | `StartInterval = 21600` (every 6 h) | sweeps `~/.local/share/opencode/tmp` past its TTL; log `~/Library/Logs/opencode-tmp-guard.log` | keep        | TTL sweep of a tmp directory: a janitor whose trigger is file age, checked on an interval. Maintenance, time-based by nature.                    |

## Surface 8 — Codex desktop scheduled tasks (4, all keep)

| name/id              | cadence                                    | state  | disposition | reason                                                                                                                                                                                                                                                   |
| -------------------- | ------------------------------------------ | ------ | ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `codex-fleet-lane-a` | `FREQ=HOURLY;BYMINUTE=0` (app-local time)  | active | keep        | Scheduled fleet-lane capacity (hourly, staggered by 15 minutes across a–d): claims and runs queue tasks through the normal pick, with the recorded kill criteria (skip at eight healthy lanes, never exceed twelve). Scheduled work, not event noticing. |
| `codex-fleet-lane-b` | `FREQ=HOURLY;BYMINUTE=15` (app-local time) | active | keep        | Scheduled fleet-lane capacity (hourly, staggered by 15 minutes across a–d): claims and runs queue tasks through the normal pick, with the recorded kill criteria (skip at eight healthy lanes, never exceed twelve). Scheduled work, not event noticing. |
| `codex-fleet-lane-c` | `FREQ=HOURLY;BYMINUTE=30` (app-local time) | active | keep        | Scheduled fleet-lane capacity (hourly, staggered by 15 minutes across a–d): claims and runs queue tasks through the normal pick, with the recorded kill criteria (skip at eight healthy lanes, never exceed twelve). Scheduled work, not event noticing. |
| `codex-fleet-lane-d` | `FREQ=HOURLY;BYMINUTE=45` (app-local time) | active | keep        | Scheduled fleet-lane capacity (hourly, staggered by 15 minutes across a–d): claims and runs queue tasks through the normal pick, with the recorded kill criteria (skip at eight healthy lanes, never exceed twelve). Scheduled work, not event noticing. |

## Basis and limits

- Dispositions rest on the registry rows, as D7 prescribes. Last
  review dates in the source rows: Surface 2a and Surface 5,
  2026-11-03 (Surface 5 rows were read from the `dezren39/darwin-nix`
  definitions, per the registry's own note); Surface 8, 2026-11-23.
  This record is a triage of the recorded definitions, not a fresh
  live census of the laptop, Mac, or Codex surfaces; a row whose
  recorded state has drifted is a registry defect under the
  registry's maintenance rule, corrected in the pass that finds it.
- No job is retired, converted, or moved by this record. A
  disposition is not an action (design §4, standing rule: nothing
  retires until its replacement has run one full cycle — no
  disposition here proposes a retirement).

## Remainder and wake

- Surface 1 (Muse cron) D7 triage remains open on #17079: the
  registry's Surface 1 table (131 jobs at the 2026-11-03 count,
  plus amendment rows) still needs a named D8 disposition per job.
  Wake: a later lane claims that remainder by fresh agent-note on
  #17079 and lands its disposition record the same way.
- #17079 stays open after this sub-slice: its acceptance also
  requires the Surface 1 triage and the D8 convert rows, the
  latter waking on #17077 closing.

Author: lane 0252-I (bravo SUSTAIN, 2026-12-04). Key: 0252-I
