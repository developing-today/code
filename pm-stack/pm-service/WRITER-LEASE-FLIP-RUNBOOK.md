# Writer-of-record lease — flip & rollback runbook

Refs #12831 (component A slice 6 of #9079). This runbook is the flip
procedure for the per-board writer-of-record lease defined in design §5
(`doc/2026-11-23T03-22-03Z_design_pm-service-workers-edition/`) and
implemented by the lease primitive landed in PR #18880 (slice 1).

**The flip is a procedure, not a flag toggle** (design §5). Boards flip
independently: prove the procedure on one satellite board before the
main board moves.

## What exists today

The lease is one row per board in the tenant DB table
`pm_writer_leases` (`board_id` PK, `writer IN ('laptop','hosted')`,
`epoch >= 1`, `heartbeat_at`, `updated_at`) —
`pm-stack/pm-service/src/tenant-store/migrations/0001_pm_tenant_store.sql`.

The only write surface is the lease store in
`pm-stack/pm-service/src/tenant-store/d1.ts`:

| Operation          | Function                                                        | Semantics                                                                                                                                                                                                                                       |
| ------------------ | --------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Read current lease | `currentWriterLease(db, boardId)`                               | The row, or `null` when no writer has ever acquired the board. This is the read a reconcile run performs before its first mutation.                                                                                                             |
| Acquire / flip     | `acquireWriterLease(db, boardId, writer, heartbeatAt)`          | One atomic statement. First acquire creates the row at epoch 1; every later acquire installs the new writer and increments the epoch in the same statement, returning the new lease. Two racing acquirers cannot both be handed the same epoch. |
| Heartbeat          | `heartbeatWriterLease(db, boardId, writer, epoch, heartbeatAt)` | Conditional on the caller still being the recorded writer at the epoch it acquired. Returns `false` when the caller has been fenced out (lease flipped or epoch moved); a fenced-out writer's heartbeat can never resurrect its claim.          |

Not yet landed (separate #12831 slices — this runbook does not depend on
improvising them): the hosted `ReconcileDO` orchestration with per-batch
epoch re-checks, and the laptop `project-reconcile.sh` startup lease
guard. Until they land, the flip steps below are executed by an operator
driving the lease store directly against the board's tenant DB, and the
verify-only first run is the incoming writer's reconcile run in
read-only mode.

## Preconditions (all must hold before a flip)

1. **Board chosen.** First flip: one satellite board. Record its
   `board_id`.
2. **Current lease read.** `currentWriterLease` output recorded
   (writer, epoch, `heartbeat_at`). If it returns `null`, this is a
   first acquire, not a flip — say so in the record; the row is created
   at epoch 1.
3. **Current writer quiesced** (design §5 step 1): no reconcile run in
   flight for the board, and either the recorded `heartbeat_at` is
   stale relative to the board's reconcile cadence or the current
   writer has explicitly released. No staleness threshold is defined in
   code today — the operator attests quiescence in the flip record;
   do not invent a number.
4. **Snapshot noted.** The board's last landed collector snapshot is
   identified (the verify-only first run is checked against it).

## Flip procedure (laptop → hosted; reverse for rollback)

1. **Quiesce** the current writer per precondition 3.
2. **Flip:** call `acquireWriterLease(db, boardId, 'hosted', now)`.
   Record the returned lease: the epoch must be exactly the previous
   epoch + 1 (or 1 on a first acquire). If the returned writer/epoch
   do not match the call, stop — do not retry blindly; re-read with
   `currentWriterLease` and record what is actually there.
3. **Verify-only first run** (design §5 step 3): the new writer runs
   reconcile in read-only/verifier mode against the last snapshot.
   Drift reports are produced; no writes are made. Record the run and
   its findings on #12831.
4. **Fence check:** the previous writer's next heartbeat (with its old
   epoch) must return `false` from `heartbeatWriterLease`, and its next
   pre-mutation `currentWriterLease` read must show the new writer at
   the new epoch. Record both observations — they are the drill
   evidence that the non-record writer aborts at its lease check.
5. **Writes resume** for the new writer. Its runs present the epoch
   from step 2 on every heartbeat and re-read the lease before each
   mutation batch; a mid-run flip stops the run at its next re-check.

## Rollback

The same procedure in reverse (design §5): quiesce the hosted writer,
`acquireWriterLease(db, boardId, 'laptop', now)` (epoch increments
again — epochs never go backwards or repeat), verify-only first laptop
run against the last snapshot, fence check on the hosted writer's old
epoch, writes resume on the laptop. A rollback is a new flip, never a
row edit: do not UPDATE `pm_writer_leases` by hand outside
`acquireWriterLease` — a hand edit can repeat an epoch and silently
un-fence a writer.

## Failure modes

- **`heartbeatWriterLease` returns `false` mid-run:** you have been
  fenced out. Stop before the next mutation; do not re-acquire from
  inside the run. Surface it in reconcile findings and on #12831.
- **Acquire returns a lease whose epoch is not previous + 1:** another
  flip raced yours. The later acquirer holds the board; the earlier
  one is fenced out at its next heartbeat/re-check. Record both
  epochs; never "fix" the row by hand.
- **A write arrives from a non-record writer:** GitHub has no fencing
  primitive, so the lease cannot physically stop a writer that ignores
  it (design §5, stated limitation). Detection is the enforcement
  surface: reconcile findings name the write via Metadata provenance
  (#9060 §12). File the detection on #12831 when it happens.

## Flip record (paste on #12831 for every flip)

```
board_id:
direction: laptop->hosted | hosted->laptop (rollback) | first acquire
pre-flip lease: writer= epoch= heartbeat_at=
quiescence evidence:
acquire result: writer= epoch= (expected previous+1)
verify-only first run: <link / findings summary>
fence check: old-writer heartbeat at old epoch -> false (observed / not yet observed)
writes resumed at:
```
