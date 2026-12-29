# Fleet queue event-prune execution evidence

- Issue: [#22556](https://github.com/developing-today/code/issues/22556)
- Lane: `oc-code-01`
- Snapshot: `2026-12-13T15:05:42.258470Z`
- Machine: laptop `amd`

## Scope and method

This read-only audit queried only aggregate fields from `events_pruned` self-log markers in the D1 queue and retained Turso copy. The query selected a count, sum of each marker's `deleted` value, first/last `created_at`, count since the D1 route began, and min/max `keep_days`; it did not select event IDs, task/worker identifiers, or event details. No prune or sweep was triggered, and no database rows were written, copied, or deleted.

The captured result is [`2026-12-13_fleet-queue-events-prune-audit.json`](2026-12-13_fleet-queue-events-prune-audit.json). The aggregation test oracle recomputes the summary fields from mocked D1/Turso aggregate rows and confirms that the output contains no row identifiers or details.

## Result

| Store | Marker rows | Sum of logged deleted counts | First marker         | Last marker          | Markers since D1 route | Recorded `keep_days` range |
| ----- | ----------: | ---------------------------: | -------------------- | -------------------- | ---------------------: | -------------------------- |
| D1    |          29 |                      189,810 | 2026-11-13 11:26:35Z | 2026-12-13 11:24:24Z |                     15 | 30–30                      |
| Turso |          23 |                            1 | 2026-11-07 05:33:22Z | 2026-11-26 11:18:35Z |                      0 | 30–3650                    |

The D1 marker stream contains recurring records through the snapshot date, all reporting a 30-day policy. The retained Turso markers show no prune record after the D1 route began; their historical `keep_days` values vary. This supports that the current D1 path leaves usable prune receipts and that the old Turso copy has no post-route prune receipt in its retained marker history.

The laptop journal independently shows the `fleet-queue-sweeper.service` starting and finishing on `2026-12-12T05:20:35-06:00` and `05:21:34-06:00`; the timer is enabled. Those unit messages do not identify which HTTP call succeeded, so the D1 self-log markers are the database-side receipt. No manual sweep was invoked.

## Limits and next step

The marker table is itself retained/pruned, so it is not a lifetime audit log. A missing Turso marker does not prove why a particular event ID is absent or present. The recent 3,612 Turso-only event IDs and common-ID timestamp discrepancies from the prior event-identity snapshot remain unexplained; this aggregate audit does not inspect those rows or claim row-content parity.

Next: keep the recent Turso-only identity delta explicitly unresolved until migration/retention evidence explains it. Do not copy/delete rows or infer a cutover-safe state from these counts alone.
