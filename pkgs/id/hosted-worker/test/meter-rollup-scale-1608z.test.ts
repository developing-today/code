import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_METER_BINDINGS_PER_PAGE,
  DEFAULT_METER_BINDINGS_PER_TICK,
  DEFAULT_METER_CONCURRENCY,
  HDR_METER_ROLLUP,
  METER_DRIVER_NAME,
  METER_ROLLUP_PATH,
  meterTick,
} from "../src/meter-rollup.ts";
import {
  WFP_ACTIVE_TENANT_SIGNAL,
  WFP_PRICING,
  WFP_READINESS_NAME,
  dailyRequestDelta,
  parsePreviousRollup,
  wfpReadiness,
} from "../src/wfp-readiness.ts";

describe("meter-rollup & wfp-readiness scale guards (1608z)", () => {
  const unusedStub = () => {
    throw new Error("should not invoke stub");
  };

  it("exports stable rollup constants and returns null when TENANCY_DB is unbound", async () => {
    assert.equal(HDR_METER_ROLLUP, "x-meter-rollup");
    assert.equal(METER_ROLLUP_PATH, "/v1/meter/rollup");
    assert.equal(METER_DRIVER_NAME, "meter_rollup_driver");
    assert.equal(DEFAULT_METER_BINDINGS_PER_PAGE, 50);
    assert.equal(DEFAULT_METER_BINDINGS_PER_TICK, 200);
    assert.equal(DEFAULT_METER_CONCURRENCY, 8);
    assert.equal(WFP_READINESS_NAME, "wfp_readiness");
    assert.equal(WFP_ACTIVE_TENANT_SIGNAL, 25);

    const res = await meterTick({}, unusedStub);
    assert.equal(res, null);
  });

  it("rejects non-positive or non-integer pagination and concurrency options with RangeError", async () => {
    const fakeDb = {
      prepare: () => {
        throw new Error("should validate options before querying DB");
      },
    } as unknown as NonNullable<Parameters<typeof meterTick>[0]["TENANCY_DB"]>;

    for (const bad of [0, -1, 1.5, Number.NaN, Number.POSITIVE_INFINITY]) {
      await assert.rejects(() => meterTick({ TENANCY_DB: fakeDb }, unusedStub, { bindings: bad }), RangeError);
      await assert.rejects(() => meterTick({ TENANCY_DB: fakeDb }, unusedStub, { maxBindings: bad }), RangeError);
      await assert.rejects(() => meterTick({ TENANCY_DB: fakeDb }, unusedStub, { concurrency: bad }), RangeError);
    }
  });

  it("computes multi-day dailyRequestDelta and ignores regressions, same-day, or malformed rollups", () => {
    assert.equal(parsePreviousRollup(null), null);
    assert.equal(parsePreviousRollup(""), null);
    assert.equal(parsePreviousRollup("{bad"), null);
    assert.deepEqual(parsePreviousRollup('{"day":"2026-12-20","requests":100}'), {
      day: "2026-12-20",
      requests: 100,
    });

    assert.equal(dailyRequestDelta(null, "2026-12-26", 500), null);
    assert.equal(dailyRequestDelta({ day: "2026-12-26", requests: 100 }, "2026-12-26", 500), null);
    assert.equal(dailyRequestDelta({ day: "2026-12-25", requests: 500 }, "2026-12-26", 400), null);
    assert.equal(dailyRequestDelta({ day: "2026-12-24", requests: 100 }, "2026-12-26", 700), 300);
  });

  it("calculates wfpReadiness base price, request/script overages, and signal threshold", () => {
    const below = wfpReadiness("2026-12-26", {
      tenants: 40,
      active: WFP_ACTIVE_TENANT_SIGNAL - 1,
      firstSeen: 2,
      dailyRequests: 100_000,
    });
    assert.equal(below.signal_met, false);
    assert.equal(below.projected_monthly_requests, 3_000_000);
    assert.equal(below.projected_monthly_usd, WFP_PRICING.baseUsdPerMonth);

    const overage = wfpReadiness("2026-12-26", {
      tenants: 1500,
      active: 1200,
      firstSeen: 10,
      dailyRequests: 1_000_000,
    });
    assert.equal(overage.signal_met, true);
    assert.equal(overage.projected_monthly_requests, 30_000_000);
    // Base $25 + 10M overage * $0.30 ($3.00) + 200 extra scripts * $0.02 ($4.00) = $32.00
    assert.equal(overage.projected_monthly_usd, 32);
  });
});
