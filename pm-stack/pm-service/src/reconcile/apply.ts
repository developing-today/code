/**
 * Apply a reconcile plan under the writer-of-record lease (#19428, the
 * wiring half of #12831's ReconcileDO port).
 *
 * Component A design §5: every reconcile run "reads the row before its
 * first mutation and aborts if it is not the recorded writer at the
 * current epoch", and the hosted writer "re-checks the lease epoch
 * before each mutation batch, so a flip mid-run stops the run instead of
 * double-writing".
 *
 * Before every batch, the first included, this module does three things:
 * 1. It re-reads the lease with `currentWriterLease`.
 * 2. It renews the heartbeat with the fenced `heartbeatWriterLease`, so a
 *    long run keeps its lease alive.
 * 3. Only then does it hand the batch to the injected `apply` seam.
 *
 * If either check fails, the run stops there:
 * - The mutations already applied stand.
 * - No later batch is applied.
 * - The abort is added to the findings as `lease-abort`, naming the batch,
 *   the reason, the expected writer and epoch, and the lease it observed.
 *
 * The heartbeat is the second check because the lease can flip between
 * the read and the batch. A fenced heartbeat matches no row, so it
 * catches a flip that lands after the read.
 */
import { currentWriterLease, heartbeatWriterLease } from "../tenant-store/d1.ts";
import type { AsyncSqlDb } from "../tenant-store/libsql-http.ts";
import type { WriterLease } from "../tenant-store/schema.ts";
import type { ReconcileFinding, ReconcileMutation, ReconcileReport } from "./engine.ts";

export const DEFAULT_BATCH_SIZE = 20;

export interface ApplyDeps {
  db: AsyncSqlDb;
  /** Applies one batch to the board. The GitHub write path is injected,
   * so this module holds no token and makes no request of its own. */
  apply(batch: readonly ReconcileMutation[]): Promise<void>;
  /** ISO timestamp for each heartbeat. */
  now(): string;
  batchSize?: number;
}

export type LeaseAbortReason = "no-lease" | "not-writer-of-record" | "heartbeat-fenced";

export interface LeaseAbort {
  atBatch: number;
  reason: LeaseAbortReason;
  expected: { writer: ReconcileReport["writer"]; epoch: number };
  observed: WriterLease | null;
  appliedBeforeAbort: number;
}

export interface ApplyResult {
  boardId: string;
  applied: number;
  batches: number;
  aborted: LeaseAbort | null;
  /** The report's findings, plus the abort when the run stopped. */
  findings: ReconcileFinding[];
}

function batches(plan: readonly ReconcileMutation[], size: number): ReconcileMutation[][] {
  const out: ReconcileMutation[][] = [];
  for (let start = 0; start < plan.length; start += size) out.push(plan.slice(start, start + size));
  return out;
}

export async function applyReconcilePlan(report: ReconcileReport, deps: ApplyDeps): Promise<ApplyResult> {
  const size = deps.batchSize ?? DEFAULT_BATCH_SIZE;
  if (!Number.isInteger(size) || size < 1) throw new Error(`batch size must be a positive integer: ${size}`);
  const expected = { writer: report.writer, epoch: report.epoch };
  let applied = 0;
  let done = 0;
  const abort = (atBatch: number, reason: LeaseAbortReason, observed: WriterLease | null): ApplyResult => {
    const aborted: LeaseAbort = { atBatch, reason, expected, observed, appliedBeforeAbort: applied };
    return {
      boardId: report.boardId,
      applied,
      batches: done,
      aborted,
      findings: [
        ...report.findings,
        {
          kind: "lease-abort",
          severity: "error",
          subjectRef: report.boardId,
          summary: `reconcile run by ${expected.writer} at epoch ${expected.epoch} stopped before batch ${atBatch}: ${reason}`,
          detail: { ...aborted },
        },
      ],
    };
  };

  const planned = batches(report.plan, size);
  for (const [index, batch] of planned.entries()) {
    const lease = await currentWriterLease(deps.db, report.boardId);
    if (!lease) return abort(index, "no-lease", null);
    if (lease.writer !== expected.writer || lease.epoch !== expected.epoch)
      return abort(index, "not-writer-of-record", lease);
    if (!(await heartbeatWriterLease(deps.db, report.boardId, expected.writer, expected.epoch, deps.now())))
      return abort(index, "heartbeat-fenced", await currentWriterLease(deps.db, report.boardId));
    await deps.apply(batch);
    applied += batch.length;
    done++;
  }
  return { boardId: report.boardId, applied, batches: done, aborted: null, findings: [...report.findings] };
}
