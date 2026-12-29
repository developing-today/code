# Fleet queue event-prune receipt readback — 2026-12-13

This read-only query summarizes retained `events_pruned` records in D1 and the
retained Turso `fleet-queue` database. The aggregate result is in
[`2026-12-13_fleet-queue-event-prune-receipts.json`](2026-12-13_fleet-queue-event-prune-receipts.json).
The query filters to `kind='events_pruned'` and returns only aggregate values
and the latest receipt's `created_at`, `cutoff`, `keep_days`, and `deleted`;
it does not return event IDs or raw `detail` JSON.

## Evidence

Read at `2026-12-13T15:03:50.824137Z`:

- **D1:** 29 retained prune receipts; no incomplete receipts. The latest is at
  `2026-12-13T11:24:24Z`, with cutoff `2026-11-13T11:24:22Z`, `keep_days=30`,
  and `deleted=12,252`. The retained receipts span cutoffs from
  `2026-10-14T11:26:35Z` through `2026-11-13T11:24:22Z`. The sum of their
  per-run deleted counts is 189,810; this is not asserted to be a unique-row
  total.
- **Turso:** 23 retained prune receipts; no incomplete receipts. The latest is
  at `2026-11-26T11:18:35Z`, before the recorded D1 route start at
  `13:23:00Z`, with cutoff `2026-10-27T11:18:35Z`, `keep_days=30`, and
  `deleted=0`. The retained history includes a `keep_days=3650` receipt.
- Source context: the D1 and Turso prune paths default to 30 days and delete
  `created_at < cutoff`; the daily local queue sweeper requests
  `{"prune":true,"keep_days":30}`. After PR #14840, the local queue broker's
  default endpoint is the D1 gateway. #22556's plan keeps the old Turso store
  read-only for a billing cycle.

## Interpretation and limits

The D1 receipts prove recorded prune invocations, including a same-day run
that reported 12,252 deletions. The latest retained Turso receipt predates the
D1 route start; no later receipt is present in the currently retained event
rows. Receipt retention means this readback is not an all-time invocation
ledger. The earlier ID snapshot was captured at `2026-12-13T09:48:31Z`, before
the D1 prune receipt at 11:24Z.

This supports a 30-day D1 retention path, but it does **not** map the 177,530
Turso-only IDs older than the nominal threshold to that prune; the reported
12,252 deletions do not identify rows. The 3,612 post-merge Turso-only IDs and
1,570 comparable common-ID timestamp differences remain unexplained. No
production mutation or row-level event read occurred.

Next: take a fresh event-ID comparison after the D1 prune and investigate the
remaining post-merge Turso-only identities and common timestamp differences.
