import { Packr } from "msgpackr";

/**
 * Per-message step bound, mirroring MAX_STEPS_PER_MESSAGE in
 * pkgs/id/src/web/collab.rs. A transaction may exceed this count, so the
 * client flushes remainder steps as the server confirms each batch.
 */
export const MAX_STEPS_PER_MESSAGE = 1000;

/**
 * Wire-size budget for one Steps message, mirroring the server frame cap
 * MAX_FRAME_BYTES (1 MiB, pkgs/id/src/frames.rs) minus a reserve for the
 * MessagePack envelope. Both editor-side splitting and outbound batching
 * use this shared bound.
 */
export const MAX_STEPS_MESSAGE_BYTES = 1024 * 1024 - 4096;

const packr = new Packr({ useRecords: false, structuredClone: true });

/** Encoded size of one step on the wire (MessagePack, same config as collab.ts). */
export function stepWireSize(step: unknown): number {
  return packr.pack(step).byteLength;
}

/**
 * The plan for the next outbound Steps batch (#26260).
 *
 * - `batch`: the prefix of pending steps that fits both budgets.
 *   `remaining` counts the steps left for later flushes — they stay
 *   unconfirmed locally and are NOT dropped.
 * - `resync-required`: the FIRST pending step alone exceeds the byte
 *   budget, so no batch can ever carry it. Previously this surfaced as
 *   an empty batch (`stepBatch` in collab.ts returns `[]`), which is
 *   indistinguishable from "nothing to send" and left the session
 *   silently stuck; the typed result is the recovery path — the caller
 *   can re-initialise from server state explicitly instead of the step
 *   vanishing into a stall.
 */
export type StepBatchPlan<T> =
  | { kind: "batch"; steps: T[]; bytes: number; remaining: number }
  | { kind: "resync-required"; reason: "step-exceeds-byte-budget"; stepBytes: number };

/**
 * Plan the next batch under the same accounting `stepBatch` applies:
 * at most MAX_STEPS_PER_MESSAGE steps and at most
 * MAX_STEPS_MESSAGE_BYTES of encoded steps, in order.
 */
export function planStepBatch<T>(steps: readonly T[], sizeOf: (step: T) => number = () => 0): StepBatchPlan<T> {
  const batch: T[] = [];
  let bytes = 0;
  for (const step of steps) {
    if (batch.length >= MAX_STEPS_PER_MESSAGE) break;
    const size = sizeOf(step);
    if (!Number.isFinite(size) || size < 0) {
      throw new RangeError(`step size must be a finite non-negative number, got ${size}`);
    }
    if (batch.length === 0 && size > MAX_STEPS_MESSAGE_BYTES) {
      return { kind: "resync-required", reason: "step-exceeds-byte-budget", stepBytes: size };
    }
    if (batch.length > 0 && bytes + size > MAX_STEPS_MESSAGE_BYTES) break;
    batch.push(step);
    bytes += size;
  }
  return { kind: "batch", steps: batch, bytes, remaining: steps.length - batch.length };
}
