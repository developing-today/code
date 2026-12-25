/**
 * Tests for the world client reconnect backoff + telemetry (#26266).
 *
 * Oracle: the documented bounds — nominal delay for attempt n is
 * min(500 * 2^n, 10_000) ms (the schedule the client has always used)
 * and the jittered delay actually scheduled must always lie inside
 * [nominal / 2, nominal]. Telemetry must reflect each attempt's delay
 * and close code, and a successful open resets the attempt count (but
 * not the lifetime total).
 */

import { describe, expect, it } from "vitest";
import {
  WORLD_RECONNECT_BASE_MS,
  WORLD_RECONNECT_MAX_MS,
  createWorldReconnectTelemetry,
  noteWorldReconnectOpen,
  recordWorldReconnect,
  worldReconnectDelayMs,
  worldReconnectNominalDelayMs,
} from "./world";

describe("world reconnect nominal backoff", () => {
  it("doubles from the base and caps at the ceiling", () => {
    expect(worldReconnectNominalDelayMs(0)).toBe(WORLD_RECONNECT_BASE_MS);
    expect(worldReconnectNominalDelayMs(1)).toBe(1000);
    expect(worldReconnectNominalDelayMs(2)).toBe(2000);
    expect(worldReconnectNominalDelayMs(4)).toBe(8000);
    expect(worldReconnectNominalDelayMs(5)).toBe(WORLD_RECONNECT_MAX_MS);
    expect(worldReconnectNominalDelayMs(20)).toBe(WORLD_RECONNECT_MAX_MS);
  });

  it("treats a negative or non-finite attempt as attempt 0", () => {
    expect(worldReconnectNominalDelayMs(-3)).toBe(WORLD_RECONNECT_BASE_MS);
    expect(worldReconnectNominalDelayMs(Number.NaN)).toBe(WORLD_RECONNECT_BASE_MS);
  });
});

describe("world reconnect jitter bounds", () => {
  it("hits the lower bound at random=0 and the nominal at random=1", () => {
    for (const attempt of [0, 1, 2, 5, 9]) {
      const nominal = worldReconnectNominalDelayMs(attempt);
      expect(worldReconnectDelayMs(attempt, () => 0)).toBe(Math.round(nominal / 2));
      expect(worldReconnectDelayMs(attempt, () => 1)).toBe(nominal);
    }
  });

  it("stays inside the bounds for arbitrary random values", () => {
    for (const attempt of [0, 1, 3, 6]) {
      const nominal = worldReconnectNominalDelayMs(attempt);
      for (const r of [0.1, 0.37, 0.5, 0.83, 0.999]) {
        const delay = worldReconnectDelayMs(attempt, () => r);
        expect(delay).toBeGreaterThanOrEqual(Math.round(nominal / 2));
        expect(delay).toBeLessThanOrEqual(nominal);
      }
    }
  });

  it("clamps an out-of-range random source into the bounds", () => {
    const nominal = worldReconnectNominalDelayMs(2);
    expect(worldReconnectDelayMs(2, () => -1)).toBe(Math.round(nominal / 2));
    expect(worldReconnectDelayMs(2, () => 7)).toBe(nominal);
  });
});

describe("world reconnect telemetry", () => {
  it("records each attempt's delay and close code, growing the backoff", () => {
    const telemetry = createWorldReconnectTelemetry();
    expect(telemetry).toEqual({
      attempts: 0,
      lastDelayMs: null,
      lastCloseCode: null,
      lastCloseReason: "",
      totalAttempts: 0,
    });

    const first = recordWorldReconnect(telemetry, { code: 1006, reason: "" }, () => 1);
    expect(first).toBe(WORLD_RECONNECT_BASE_MS); // attempt 0 at the nominal bound
    expect(telemetry.attempts).toBe(1);
    expect(telemetry.totalAttempts).toBe(1);
    expect(telemetry.lastDelayMs).toBe(first);
    expect(telemetry.lastCloseCode).toBe(1006);

    const second = recordWorldReconnect(telemetry, { code: 1012, reason: "restart" }, () => 1);
    expect(second).toBe(1000); // attempt 1 nominal — backoff grew
    expect(telemetry.attempts).toBe(2);
    expect(telemetry.lastCloseCode).toBe(1012);
    expect(telemetry.lastCloseReason).toBe("restart");
  });

  it("a successful open resets attempts but keeps the lifetime total and last close", () => {
    const telemetry = createWorldReconnectTelemetry();
    recordWorldReconnect(telemetry, { code: 1006, reason: "" }, () => 0);
    recordWorldReconnect(telemetry, { code: 1006, reason: "" }, () => 0);
    noteWorldReconnectOpen(telemetry);
    expect(telemetry.attempts).toBe(0);
    expect(telemetry.totalAttempts).toBe(2);
    expect(telemetry.lastCloseCode).toBe(1006);
    // The next disconnect starts the backoff schedule over.
    expect(recordWorldReconnect(telemetry, { code: 1001, reason: "" }, () => 1)).toBe(WORLD_RECONNECT_BASE_MS);
  });
});
