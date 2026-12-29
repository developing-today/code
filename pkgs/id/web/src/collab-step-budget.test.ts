import { describe, expect, it } from "vitest";
import { MAX_STEPS_MESSAGE_BYTES, MAX_STEPS_PER_MESSAGE, planStepBatch, stepWireSize } from "./collab-step-budget";

// Oracle: #26260 — the step budget mirrors the server caps
// (MAX_STEPS_PER_MESSAGE in pkgs/id/src/web/collab.rs; MAX_FRAME_BYTES
// 1 MiB in pkgs/id/src/frames.rs minus the envelope reserve), and
// budget exhaustion must be a typed, recoverable outcome — never a
// silently dropped step.
describe("budget constants", () => {
  it("mirror the server caps", () => {
    expect(MAX_STEPS_PER_MESSAGE).toBe(1000);
    expect(MAX_STEPS_MESSAGE_BYTES).toBe(1024 * 1024 - 4096);
  });
});

describe("stepWireSize", () => {
  it("returns a positive deterministic encoded size", () => {
    const step = { stepType: "replace", from: 1, to: 2 };
    expect(stepWireSize(step)).toBeGreaterThan(0);
    expect(stepWireSize(step)).toBe(stepWireSize(step));
  });

  it("grows with payload size", () => {
    expect(stepWireSize("x".repeat(500))).toBeGreaterThan(stepWireSize("x"));
  });
});

describe("planStepBatch", () => {
  it("batches everything when under budget", () => {
    const plan = planStepBatch([1, 2, 3], () => 10);
    expect(plan).toEqual({ kind: "batch", steps: [1, 2, 3], bytes: 30, remaining: 0 });
  });

  it("batches an empty input as an empty batch, not a resync", () => {
    expect(planStepBatch([], () => 10)).toEqual({ kind: "batch", steps: [], bytes: 0, remaining: 0 });
  });

  it("at the count budget, takes exactly MAX_STEPS_PER_MESSAGE", () => {
    const steps = Array.from({ length: MAX_STEPS_PER_MESSAGE }, (_, i) => i);
    const plan = planStepBatch(steps, () => 0);
    expect(plan.kind).toBe("batch");
    if (plan.kind === "batch") {
      expect(plan.steps).toHaveLength(MAX_STEPS_PER_MESSAGE);
      expect(plan.remaining).toBe(0);
    }
  });

  it("over the count budget, defers the remainder instead of dropping it", () => {
    const steps = Array.from({ length: MAX_STEPS_PER_MESSAGE + 5 }, (_, i) => i);
    const plan = planStepBatch(steps, () => 0);
    expect(plan.kind).toBe("batch");
    if (plan.kind === "batch") {
      expect(plan.steps).toHaveLength(MAX_STEPS_PER_MESSAGE);
      expect(plan.remaining).toBe(5);
    }
  });

  it("at the byte budget, fills the batch exactly", () => {
    const half = MAX_STEPS_MESSAGE_BYTES / 2;
    const plan = planStepBatch(["a", "b"], () => half);
    expect(plan).toEqual({ kind: "batch", steps: ["a", "b"], bytes: MAX_STEPS_MESSAGE_BYTES, remaining: 0 });
  });

  it("over the byte budget, stops before the step that does not fit and defers it", () => {
    const plan = planStepBatch(["a", "b", "c"], (step) => (step === "a" ? MAX_STEPS_MESSAGE_BYTES - 10 : 100));
    expect(plan.kind).toBe("batch");
    if (plan.kind === "batch") {
      expect(plan.steps).toEqual(["a"]);
      expect(plan.remaining).toBe(2);
    }
  });

  it("a first step that alone exceeds the byte budget yields the typed resync-required result", () => {
    const plan = planStepBatch(["huge", "later"], () => MAX_STEPS_MESSAGE_BYTES + 1);
    expect(plan).toEqual({
      kind: "resync-required",
      reason: "step-exceeds-byte-budget",
      stepBytes: MAX_STEPS_MESSAGE_BYTES + 1,
    });
  });

  it("an oversize step that is not first is deferred, not a resync", () => {
    const plan = planStepBatch(["small", "huge"], (step) => (step === "huge" ? MAX_STEPS_MESSAGE_BYTES + 1 : 10));
    expect(plan.kind).toBe("batch");
    if (plan.kind === "batch") {
      expect(plan.steps).toEqual(["small"]);
      expect(plan.remaining).toBe(1);
    }
  });

  it("fails closed when sizeOf returns NaN, non-finite, or negative sizes", () => {
    for (const badSize of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, -1, -0.5]) {
      expect(() => planStepBatch(["a", "b"], () => badSize)).toThrow(RangeError);
    }
    expect(() => planStepBatch(["ok", "bad", "later"], (step) => (step === "bad" ? Number.NaN : 10))).toThrow(
      RangeError,
    );
  });
});
