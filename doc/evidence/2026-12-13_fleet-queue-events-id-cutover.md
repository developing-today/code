# Fleet queue event-ID comparison — 2026-12-13

This read-only slice compares exact `events.id` sets between the active D1
queue database and the retained Turso `fleet-queue` database. The aggregate
snapshot is in [`2026-12-13_fleet-queue-events-id-snapshot.json`](2026-12-13_fleet-queue-events-id-snapshot.json).

## Evidence

- Snapshot completed at `2026-12-13T08:57:10.078342Z`. The D1 count/max-ID
  watermark was captured at `08:55:38.751269Z`; the Turso watermark at
  `08:55:39.077615Z`. The per-store count was unchanged after paging. These
  watermarks are close in time but are not one atomic cross-store snapshot.
- D1 contains **517,649** event IDs; Turso contains **431,252**. The exact ID
  intersection is **250,082**. D1-only IDs: **267,567**; Turso-only IDs:
  **181,170**. The row-count delta (+86,397) equals D1-only minus Turso-only.
- All **267,567** D1-only rows have timezone-aware `created_at` values at or
  after the recorded D1 route start (`2026-11-26T13:23:00Z`) and merge time
  (`2026-11-26T13:29:38Z`). None falls before the route start or within the
  transition interval.
- Turso-only rows do not have a single supported explanation: **177,530**
  timestamped before the D1 route start, **3,612** at or after the merge time,
  and **28** have legacy timezone-naive timestamps that cannot be safely
  attributed to a UTC window.
- For common IDs, **249,510** timestamp pairs are timezone-comparable; **1,560**
  differ. The other **572** common IDs include at least one timezone-naive
  timestamp and are not compared as instants.

The event table uses an integer autoincrement primary key and stores
`created_at`. The measurement queried only those two columns, paged by integer
ID to each store's captured maximum, and emitted aggregate counts only. It did
not read `detail`, task/worker fields, or expose event IDs. No production rows
were copied, deleted, or written.

## Verdict and limit

The D1-only identity set is consistent with post-cutover D1 writes, but this
snapshot alone does not prove that cause. The Turso-only identities, including
some timestamped after the merge, and common-ID timestamp differences remain
unexplained. This is identity and timestamp evidence, **not row-content parity**;
the #22556 cutover parity criterion remains unchecked.

Next slice: reconcile the Turso-only IDs and comparable common timestamp
differences against event-retention and migration history, keeping any
unsupported cause unresolved. Do not copy/delete rows or perform a live
cutover from this measurement.
