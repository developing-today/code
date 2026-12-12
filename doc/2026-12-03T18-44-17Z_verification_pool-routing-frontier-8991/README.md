# Verification — pool-routing frontier of epic #8991 after #1352 and #16762 closed

Dated record for slice #19324 of programme epic
[#8991](https://github.com/developing-today/code/issues/8991)
(pool routing — pool intelligence, live dispatch, and routing control).
Lane 1222-I, delta PRESS run of 2026-12-03. All states below were read
live firsthand via the REST API on 2026-12-03 between 18:31Z and
18:39Z; nothing is carried over from an earlier record unverified.

## Why this record

Lane 0237-N's frontier record of 2026-12-01 (slice #18173, posted on
#1340) left the #8991 frontier at three open members of child epic
#1334 — #1340, #1342, #1352 — with #1340's sole unmet criterion gated
on #16904, whose live-broker acceptance was in turn gated on the
queue transport incident #16762. Two of those gates have since moved,
and one frontier member has closed. This record re-verifies the whole
frontier so the next lane does not re-derive it.

## Evidence

| Item                            | State on 2026-12-01 record                                                           | State read live 2026-12-03                                                                                                                                                 | Note                                                                                                                                                                                                                                                                                                  |
| ------------------------------- | ------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| #1334 sub-issue roster          | 14 children, 3 open (#1340, #1342, #1352)                                            | 14 children, **2 open** (#1340, #1342); 12 closed                                                                                                                          | Roster read via the sub-issues API this slice; membership unchanged, #1352 moved to closed.                                                                                                                                                                                                           |
| #1352 program tending           | OPEN, stood off as live-owned by its scheduled job                                   | **CLOSED** (updated 2026-12-03T15:38:41Z, `status/in-review` label residue)                                                                                                | The scheduled-care tracker has ended; it is no longer a frontier member.                                                                                                                                                                                                                              |
| #16762 queue transport incident | OPEN — gate for #16904's live-broker acceptance                                      | **CLOSED** (updated 2026-12-02T17:03:27Z)                                                                                                                                  | Closure postdates #1340's 2026-12-02T11:58Z re-grade note, which still recorded it open. The incident gate is discharged.                                                                                                                                                                             |
| #16904 telemetry stamps defect  | OPEN, completion half proven on main, live acceptance gated on #16762                | OPEN, `queue/blocked` (updated 2026-12-03T05:36:39Z)                                                                                                                       | Latest note (2026-12-03T05:33Z): the exact current-main queue-broker package build was dispatched as Fleet run #47043718082; the broker still served the old models endpoint at that note; PR #18679 (serialized Nix check harness) is merged. No live claim: last claim marker 2026-11-29.           |
| #1340 meta-reviewer             | OPEN, criterion 1 sole unmet, wake = #16904 closes or records live-broker acceptance | OPEN, `status/blocked` (updated 2026-12-03T12:02:03Z)                                                                                                                      | Re-grade of 2026-12-03 (queue task 25456, parked): criteria 2 and 3 satisfied; criterion 1 still unmet. The telemetry surface changed: `fleet queue models --days 2/14 --json` now returns cross-task stamped model groups, but no pool or effort outcome tables — not yet the required daily review. |
| #1342 controlled pool tests     | OPEN, `status/blocked` on its own record                                             | OPEN, `status/blocked`, `work/assigned` (unchanged since 2026-11-29T16:23:46Z)                                                                                             | No movement this slice; no claim, no new evidence. It remains a frontier member on its own record.                                                                                                                                                                                                    |
| #8991 epic itself               | OPEN, priority/normal                                                                | OPEN, priority/normal, `epic/pool-routing` (direct meta read this slice: state open, labels include `epic/pool-routing` + `priority/normal`, updated 2026-12-01T09:25:40Z) | Criterion 1 of the epic (every child carries `epic/pool-routing`) was verified in slice #17154 and is not re-opened here.                                                                                                                                                                             |

## The frontier now

Exactly two open members, both under #1334:

1. **#1340** — blocked only on criterion 1 (per-pool / per-effort
   outcome tables from real fleet data).
2. **#1342** — blocked on its own record, unmoved since 2026-11-29.

## Wake (machine-checkable)

- **Primary:** queue task **26552** (#16904's broker acceptance/deploy
  task) reaches a terminal state, or #16904 closes. Then: re-run
  `fleet queue models --days 14 --json`; if pool and effort outcome
  tables are served and one full daily window of stamped rows exists,
  #1340 criterion 1 can be graded and #1340 closed on its own record.
- **Secondary:** any new comment or label change on #1342 — it has
  been silent since 2026-11-29 and is the frontier's stale member;
  its own record governs what unblocks it.

## What this slice did not do

No frontier issue was closed, re-labelled, or re-graded by this
slice. Verdicts on #1340, #1342, and #16904 stay with their own
records; this record only re-verifies state and re-arms the wake
after #16762's closure discharged the incident gate underneath
#16904.

Key: 1222-I.
