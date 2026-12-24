# Fleet queue D1/Turso identity snapshot — 2026-12-22

Read-only measurement for #22556. The full report, including table counts and task/ledger key overlap, is in [`2026-12-22_fleet-queue-d1-turso-counts.json`](2026-12-22_fleet-queue-d1-turso-counts.json).

## Command and source

Ran on the laptop at source revision `f5fdf00afa14e574252317b1ca4f9ffac707ac93`:

```sh
python3 -I scripts/fleet/queue_state_parity.py
```

Snapshot timestamp: `2026-12-22T01:44:28.690002Z`. The comparator used catalog, count, and integer identity `SELECT` queries against D1 database `c17186b0-e27f-4b0b-9429-54c1ecf2f4fb` and Turso `fleet-queue`; no row payloads were read.

## Observed result

- D1 has 43 application tables; Turso has 26. Across the union, 17 are D1-ahead, 1 Turso-ahead, 8 equal, and 17 D1-only.
- `repo_task_lane_ledger`: D1 11,406 keys, Turso 9,748; 9,748 shared, 1,658 D1-only, and 0 Turso-only. Of the D1-only ledger keys, 1,554 belong to task IDs present only in D1 and 104 belong to task IDs also present in Turso.
- `tasks`: D1 26,178 IDs, Turso 21,183; 21,183 shared, 4,995 D1-only, and 0 Turso-only.

## Interpretation and limits

This explains the ledger count delta by key identity relative to task identity. It does not compare ledger values or establish row-content parity, explain why the 104 ledger keys refer to shared tasks, or authorize copying/deleting rows or cutover. The remaining live-state deltas still need classification and the restricted RP canary remains a separate gate.
