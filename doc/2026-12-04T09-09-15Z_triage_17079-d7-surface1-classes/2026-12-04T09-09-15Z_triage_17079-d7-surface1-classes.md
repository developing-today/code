# D7 triage — Surface 1 sub-slice 2: watchdog/probe class and spent runonce class (#17079)

Issue: #17079 (C2-S4 of #9570), D7 Surface 1 (Muse cron) triage,
sub-slice 2, claimed by lane 0252-I
(https://github.com/developing-today/code/issues/17079#issuecomment-7406910490).
Date: 2026-12-04. Source of truth: `doc/fleet-schedule-registry.md`
as read on main `aad61bae677e15b2740db1def3b17f170b76ee1c`, per design
D7/D8 in `doc/2026-11-26T07-52-58Z_design_c2_event_pipeline/`
(PR #15450). Sub-slice 1 (the small surfaces) is the record at
`doc/2026-12-04T09-03-50Z_triage_17079-d7-small-surfaces/`.

## Scope

The registry's Surface 1 table holds 146 rows (the header's
"131 jobs at 2026-11-03" count is stale by the registry's own
amendment notes). This record dispositions two bounded classes
in full — 12 rows — chosen because the registry's own fields
decide them: a job's recorded title/cadence either makes it a
failure/reachability/silence probe, or makes its schedule a
single past instant. The other 134 Surface 1 rows are NOT
dispositioned here; they are the named remainder, woken below.
`closure-watchdog` was considered for the watchdog class and
deliberately left to the remainder: it corrects wrongful issue
closures (an event-noticing corrective), which is neither a
reachability probe nor decided by its name alone.

## Class A — watchdog/probe rows: to C3 (6)

D8's to-C3 class: a job whose failure is itself the event,
including reachability checks and silence detectors (design
examples: `pm-quota-watchdog`, `pm-tunnel-watchdog`,
`conductor-silence`, the dispatch-health probe). The C2
governing table states the same rule: jobs whose failure is
itself the event move to C3, not C2. To C3 is a disposition,
not a move: nothing changes under C2, and no job here is
altered by this record.

| id                             | title (as recorded)                                                                                                                      | cadence          | state   | disposition | reason                                                                                                                                                                                         |
| ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | ------- | ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `felix-fleet-machine-watchdog` | Fleet machine watchdog: amd-6 health record (30 min)                                                                                     | `interval@30m`   | enabled | to C3       | Probes amd-6 through the fleet shell transport and refreshes its health record — a reachability/health probe. D8 puts reachability checks to C3.                                               |
| `fleet-watchdog`               | Fleet watchdog — 15m check for stuck, failing, or silent fleet jobs                                                                      | `interval@15m`   | enabled | to C3       | Checks for stuck, failing, or silent fleet jobs — failure and silence detection; the absence/failure is the event (D8's conductor-silence analogue).                                           |
| `openclaw-gateway-death-watch` | OpenClaw gateway-death watch — 15m off-box probe (#8427)                                                                                 | `interval@15m`   | enabled | to C3       | Off-box probe for gateway death — a reachability check whose failure is the event.                                                                                                             |
| `page-health-push`             | PM-notify daily canary — DO liveness + yesterday's heartbeat receipt (narrowed from the 5-minute page-check watch, #8569 Phase 2 step 4) | `daily@06:47:00` | enabled | to C3       | Canary reading DO liveness and heartbeat receipt — a liveness/reachability check (narrowed form of the #8569 page-check watch).                                                                |
| `globalping-watch`             | Globalping routine watch of our pages                                                                                                    | `interval@1h`    | enabled | to C3       | Routine watch of our pages — external reachability monitoring; failure of a watched page is the event.                                                                                         |
| `main-ci-failure-fix-trigger`  | Main-CI failure → fix session trigger + CI run-silence probe — four repos (10m)                                                          | `interval@10m`   | enabled | to C3       | Triggers on main-CI failure and probes CI run-silence — the failure (and the silence) is the event; the design's governing table assigns jobs whose failure is itself the event to C3, not C2. |

## Class B — spent runonce rows: retire (6)

D8's retire class: does nothing useful today. A `runonce` job
has exactly one firing instant; every row below records an
instant between 2026-10-03 and 2026-11-05, all past at this
record's date (2026-12-04). Whether each fired or was missed,
its schedule is spent and it can never fire again as defined.
Retire here is a disposition of the recorded definition, not
an action on any live scheduler; removing a spent definition
from a live surface is operator work that follows the
disposition, in the same pass as any registry correction it
implies (registry maintenance rule).

| id                                     | title (as recorded)                                                            | runonce instant               | state    | disposition | reason                                                                                                                                      |
| -------------------------------------- | ------------------------------------------------------------------------------ | ----------------------------- | -------- | ----------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `agentfs-llmwiki-sat-pm`               | agent-fs / llm-wiki reminder — Sat late afternoon                              | `runonce@2026-10-03T16:12:00` | disabled | retire      | One-off Saturday-afternoon reminder; its single instant passed 2026-10-03 and the row is disabled. A spent schedule cannot fire again.      |
| `turso-v2-meter-recheck`               | Turso v2 storage meter recheck                                                 | `runonce@2026-10-31T15:30:00` | disabled | retire      | One-off recheck; instant passed 2026-10-31 and the row is disabled.                                                                         |
| `openai2-popesdrew-token-reshare-nov4` | OpenAI 2 (popesdrew) token re-share — shared access expires Nov 4, 4:01 PM CST | `runonce@2026-11-04T09:12:00` | enabled  | retire      | One-off token re-share tied to a Nov 4 expiry; instant passed 2026-11-04. Recorded enabled, but a runonce in the past has no future firing. |
| `opendesign-cookie-reimport-nov5`      | OpenDesign quota cookie re-import (expires Nov 6)                              | `runonce@2026-11-05T09:12:00` | enabled  | retire      | One-off cookie re-import ahead of a Nov 6 expiry; instant passed 2026-11-05.                                                                |
| `verx-q3-valuation`                    | VERX Q3 valuation update (migrated from ChatGPT)                               | `runonce@2026-11-05T08:00:00` | enabled  | retire      | One-off Q3 valuation update; instant passed 2026-11-05.                                                                                     |
| `outside-schedulers-cleanup`           | Clean up retired Gemini + ChatGPT scheduled tasks                              | `runonce@2026-11-05T10:00:00` | enabled  | retire      | One-off cleanup of already-retired Gemini + ChatGPT scheduled tasks; instant passed 2026-11-05.                                             |

## Basis and limits

- Dispositions rest on the registry rows, as D7 prescribes
  (Surface 1 rows' last review: 2026-11-03, with the amendment
  notes recorded in the registry's Verification section). This
  is a triage of the recorded definitions, not a fresh live
  census of the Muse scheduler; a row whose live state has
  drifted from its record is a registry defect under the
  registry's maintenance rule.
- The four `runonce` rows recorded `enabled` with past instants
  are the sharpest form of the point: on the recorded facts
  they assert a live schedule that cannot fire. If a live read
  shows one was re-armed or already removed, the registry row
  is corrected in that pass and this disposition lapses for it.

## Remainder and wake

- Surface 1 remainder: 134 rows still need a named D8
  disposition per job on #17079. Wake: a later lane claims the
  remainder (or a further bounded class of it) by fresh
  agent-note on #17079 and lands its record the same way.
- #17079 stays open: its acceptance also requires the Surface 1
  remainder and the D8 convert rows, the latter waking on
  #17077 closing.

Author: lane 0252-I (bravo SUSTAIN, 2026-12-04). Key: 0252-I
