# Fleet queue event-retention eligibility — 2026-12-13

This read-only slice classifies the event-ID differences from the earlier
[`event-ID snapshot`](2026-12-13_fleet-queue-events-id-snapshot.json) against
the source-level 30-day prune threshold. The refreshed aggregate snapshot is
[`2026-12-13_fleet-queue-events-retention-snapshot.json`](2026-12-13_fleet-queue-events-retention-snapshot.json).

## Retention rule and limits

- The D1 queue verb defaults `keep_days` to 30, computes a UTC cutoff as
  `now - keep_days * 86400`, and deletes rows with `created_at < cutoff`
  (`pkgs/fleet/hosted-worker/src/queue.ts:4122-4129`; D1 store delete at
  `d1-queue-store.ts:697-700`).
- The native Turso `/events-prune` verb and `/sweep` also default `keep_days`
  to 30 and use the same strict `< cutoff` deletion (`core.rs:1990-2030`,
  `sweep.rs:279-283`). The daily `fleet-queue-sweeper` timer invokes the local
  broker `/sweep` with `{"prune":true,"keep_days":30}` (`home/common/default.nix:1177-1231`).
  After the #14840 cutover, `DEFAULT_TURSO_URL` points to the D1 gateway
  (`core.rs:10`), so this is the configured D1 prune path. The issue keeps
  Turso read-only for a billing cycle; this snapshot does not show a prune run
  against the retained Turso database.
- The snapshot's nominal cutoff is 30 days before its start time,
  `2026-11-13T09:46:36.455662Z`. Age buckets mean **eligible by timestamp**
  under that nominal rule; they do not prove which prune command ran or that a
  particular row was deleted. The two stores were read separately, and no
  prune event details or event payloads were read.

## Evidence

At `2026-12-13T09:48:31.058186Z`, the per-store watermarks counted 518,503 D1
rows and 431,262 Turso rows. Exact identity comparison found 250,092 common,
268,411 D1-only and 181,170 Turso-only event IDs.

- All **177,530** Turso-only IDs with timezone-aware timestamps before the D1
  route start are older than the nominal 30-day cutoff and are therefore
  retention-eligible under the current rule. This is consistent with D1
  pruning while the retained Turso copy is read-only, but does not prove the
  prune invocation or account for when the rows left D1.
- **3,612** Turso-only IDs are at or after the D1 merge and remain within the
  nominal retention window. Retention does not explain these identities.
- **28** Turso-only IDs have timezone-naive timestamps; their retention age is
  unknown.
- All **268,411** D1-only IDs are within the nominal retention window and at
  or after the D1 merge. **1,570** common-ID timestamps differ despite being
  timezone-comparable; **572** common IDs have at least one naive timestamp.

Only aggregate counts and timestamp buckets are recorded. Event IDs, `detail`,
worker/task fields, and credentials are not emitted. No rows were copied,
deleted, or written.

## Verdict and next slice

The 30-day policy makes the old Turso-only IDs eligible for pruning, but no
execution receipt proves that D1 pruned those specific rows. The 3,612
post-merge Turso-only IDs and common timestamp differences remain unexplained.
This is not row-content parity and does not authorize cutover.

Next: verify historical prune invocation/receipt evidence, then investigate
post-merge Turso-only IDs and common timestamp mismatches; preserve unknowns
unless supported by evidence.
