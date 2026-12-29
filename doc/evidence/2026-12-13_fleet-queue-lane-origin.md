# Fleet queue lane origin snapshot — 2026-12-13

- **Captured:** 2026-12-13T14:27:25.675768Z
- **Source:** live D1 database `c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`, retained Turso database `fleet-queue`, and checked-in migration/runtime code
- **Method:** `python3 -I scripts/fleet/queue_lane_origin.py`; SELECT-only lane-key and distinct claim-event-key reads; migration seed keys parsed from `pkgs/fleet/migrations/0020_lane_identity.sql`
- **Oracle:** exact set difference, partitioned by migration-seed membership and claim-event membership; exhaustive small-set test verifies the classes partition the D1-only set
- **Output:** aggregate counts only; no lane identifiers, row payloads, or credentials are recorded

| D1-only lane-key class                   | Count |
| ---------------------------------------- | ----: |
| D1-only keys                             |    88 |
| Explicit migration 0020 seeds (16 total) |     0 |
| With a D1 `claimed` event                |    63 |
| Without a D1 `claimed` event             |    25 |

All 88 D1-only keys are outside the migration's explicit 16-lane seed set. The current queue implementation auto-registers an unknown lane before processing a claim (`pkgs/fleet/hosted-worker/src/queue.ts`, `verbClaim` lane preamble), so the 63 keys with claim events are consistent with runtime-created lane registrations. A claim event proves use, not the original row-creation path. The 25 keys without claim events have no origin evidence in this check; absence of a claim event does not prove a lane is unused. The 88-key delta is therefore only partly explained, and this snapshot does not establish table-wide parity or authorize data movement or cutover.

The machine-readable report is [`2026-12-13_fleet-queue-lane-origin.json`](2026-12-13_fleet-queue-lane-origin.json).
