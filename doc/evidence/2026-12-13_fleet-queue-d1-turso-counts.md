# Fleet queue D1/Turso row-count snapshot — 2026-12-13

This is a read-only measurement for #22556, not a cutover or reconciliation instruction.

## Command and source

Ran on the laptop (`amd`) at `origin/main` source revision `cff1660aa2353a51a8bbb58c2fcfe4edaf951f40`:

```sh
python3 -I scripts/fleet/queue_state_parity.py
```

The operator script queries table names and row counts only, using `SELECT`; it emitted no row contents or credentials. It identified D1 database `c17186b0-e27f-4b0b-9429-54c1ecf2f4fb` and the `fleet-queue` Turso comparison database. The full per-table output, including the script's timestamp and read-only marker, is in [`2026-12-13_fleet-queue-d1-turso-counts.json`](2026-12-13_fleet-queue-d1-turso-counts.json).

Snapshot timestamp: `2026-12-13T02:33:01.681298Z`.

## Observed result

- D1: 41 application tables; Turso: 26.
- Across the 41 table names: 17 have more rows in D1, 1 has more in Turso, 8 have equal counts, and 15 exist only in D1.
- Selected live-state counts: `tasks` D1 25,606 vs Turso 21,183 (+4,423); `events` 508,752 vs 431,185 (+77,567); `checkpoints` 15,124 vs 11,209 (+3,915); `leases` 19 vs 50 (-31); `lanes` 349 vs 263 (+86); `workers` 152 vs 129 (+23); `placement_sessions` 8,555 vs 1,404 (+7,151); `repo_task_lane_ledger` 10,959 vs 9,748 (+1,211).
- D1-only tables include `task_history` (13,240), `task_notes` (211), `task_deps` (851), and `queue_links` (36,840). The JSON records all remaining names and counts.

## Interpretation and limits

This records a current count delta for every table the comparator found. It does **not** establish row-level parity, explain the origin or correctness of each delta, establish which tables are live at cutover, or authorize copying or deleting rows. In particular, this is not acceptance of the eventual cutover parity gate: the measured differences still need classification against the intended migration scope before any cutover decision.

The script itself sets `read_only: true` and states that count differences are evidence for an operator decision, never an instruction to copy or delete rows.
