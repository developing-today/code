import { describe, expect, test } from "bun:test";
import { decideGpu, reviewCadence, reviewDue, tuneGpu, DEFAULT_GPU_TUNING, type GpuState } from "../src/gpu-tuning";

const base: GpuState = {
  running: false,
  runtime_seconds: 0,
  idle_seconds: 0,
  queued_uncached: 0,
  recent_total: 100,
  recent_cache_hits: 50,
  free_available: true,
  other_pool_can_handle: false,
};

describe("gpu tuning", () => {
  test("never indefinite: hard cap turns off", () => {
    expect(decideGpu({ ...base, running: true, runtime_seconds: 1800 }).action).toBe("off");
  });
  test("off when no longer free", () => {
    expect(decideGpu({ ...base, running: true, runtime_seconds: 61, free_available: false }).action).toBe("off");
  });
  test("idle tail cut past billed minimum, not before", () => {
    expect(decideGpu({ ...base, running: true, runtime_seconds: 300, idle_seconds: 121 }).action).toBe("off");
    expect(decideGpu({ ...base, running: true, runtime_seconds: 30, idle_seconds: 121 }).action).toBe("hold");
  });
  test("start needs queue + uncached ratio", () => {
    expect(decideGpu({ ...base, queued_uncached: 5 }).action).toBe("hold");
    expect(decideGpu({ ...base, queued_uncached: 50, recent_cache_hits: 95 }).action).toBe("hold");
    expect(decideGpu({ ...base, queued_uncached: 50 }).action).toBe("on");
  });
  test("daily then weekly review", () => {
    expect(reviewCadence(DEFAULT_GPU_TUNING, new Date("2027-01-05"))).toBe("daily");
    expect(reviewCadence(DEFAULT_GPU_TUNING, new Date("2027-02-01"))).toBe("weekly");
    expect(reviewDue({ ...DEFAULT_GPU_TUNING, last_review_on: "2027-01-02" }, new Date("2027-01-03"))).toBe(true);
    expect(reviewDue({ ...DEFAULT_GPU_TUNING, last_review_on: "2027-02-01" }, new Date("2027-02-03"))).toBe(false);
  });
  test("tuning bounded, cap never removed", () => {
    const t = tuneGpu(DEFAULT_GPU_TUNING, { idle_billed_ratio: 0.9, queue_wait_p95_seconds: 0, utilization: 0.1 });
    expect(t.min_queue_to_start).toBeGreaterThan(DEFAULT_GPU_TUNING.min_queue_to_start);
    expect(t.max_runtime_seconds).toBeLessThanOrEqual(1800);
  });
});
