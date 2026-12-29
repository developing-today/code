# Fleet queue lane identity snapshot — 2026-12-13

- **Captured:** 2026-12-13T12:28:55.726621Z
- **Source:** live D1 database `c17186b0-e27f-4b0b-9429-54c1ecf2f4fb` and retained Turso database `fleet-queue`
- **Method:** `python3 -I scripts/fleet/queue_lane_parity.py`; one `SELECT lane_id FROM lanes ORDER BY lane_id` per store, using named Fleet credentials in memory
- **Oracle:** exact set intersection/difference; exhaustive finite-set property test checks both partitions (`count = overlap + one-sided count`)
- **Output:** aggregate counts only; no lane identifiers, row payloads, or credentials are recorded

| Measure                        | Count |
| ------------------------------ | ----: |
| D1 lane identities             |   351 |
| Retained Turso lane identities |   263 |
| Present in both                |   263 |
| D1-only                        |    88 |
| Turso-only                     |     0 |

All 263 retained Turso lane keys are present in D1; D1 has 88 additional lane keys. This is identity-set evidence only. It does not compare lane attributes or prove row-level/table-wide parity, explain why D1 has extra identities, or authorize copying/deleting data or cutover. The machine-readable report is [`2026-12-13_fleet-queue-lane-identities.json`](2026-12-13_fleet-queue-lane-identities.json).
