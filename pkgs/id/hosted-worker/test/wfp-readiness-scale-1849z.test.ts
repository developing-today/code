import assert from "node:assert/strict";
import test from "node:test";
import {
  WFP_ACTIVE_TENANT_SIGNAL,
  WFP_PRICING,
  WFP_READINESS_NAME,
  dailyRequestDelta,
  parsePreviousRollup,
  wfpReadiness,
} from "../src/wfp-readiness.ts";

test("parsePreviousRollup rejects malformed payloads and accepts valid JSON objects", () => {
  assert.equal(parsePreviousRollup(undefined), null);
  assert.equal(parsePreviousRollup(null), null);
  assert.equal(parsePreviousRollup(""), null);
  assert.equal(parsePreviousRollup(42), null);
  assert.equal(parsePreviousRollup("{"), null);
  assert.equal(parsePreviousRollup("null"), null);
  assert.equal(parsePreviousRollup('"string"'), null);
  assert.deepEqual(parsePreviousRollup('{"day":"2026-12-20","requests":12345}'), {
    day: "2026-12-20",
    requests: 12345,
  });
});

test("dailyRequestDelta guards invalid dates, same-day rollups, counter resets, and non-finite numbers", () => {
  assert.equal(dailyRequestDelta(null, "2026-12-25", 100), null);
  assert.equal(dailyRequestDelta({ day: 20261224, requests: 10 }, "2026-12-25", 100), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-24", requests: "10" }, "2026-12-25", 100), null);
  assert.equal(dailyRequestDelta({ day: "bad-date", requests: 10 }, "2026-12-25", 100), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-25", requests: 10 }, "2026-12-25", 100), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-24", requests: 500 }, "2026-12-25", 499), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-24", requests: 100 }, "2026-12-25", Number.POSITIVE_INFINITY), null);

  assert.equal(dailyRequestDelta({ day: "2026-12-24", requests: 100 }, "2026-12-25", 100), 0);
  assert.equal(dailyRequestDelta({ day: "2026-12-15", requests: 1_000 }, "2026-12-25", 11_000), 1_000);
});

test("wfpReadiness evaluates signal threshold, included allowances, and large fleet overages", () => {
  assert.equal(WFP_READINESS_NAME, "wfp_readiness");
  assert.equal(WFP_ACTIVE_TENANT_SIGNAL, 25);

  const zero = wfpReadiness("2026-12-25", { tenants: 0, active: 0, firstSeen: 0, dailyRequests: 0 });
  assert.equal(zero.projected_monthly_usd, WFP_PRICING.baseUsdPerMonth);
  assert.equal(zero.signal_met, false);

  const justUnder = wfpReadiness("2026-12-25", {
    tenants: 100,
    active: WFP_ACTIVE_TENANT_SIGNAL - 1,
    firstSeen: 10,
    dailyRequests: 666_666,
  });
  assert.equal(justUnder.signal_met, false);
  assert.equal(justUnder.projected_monthly_usd, WFP_PRICING.baseUsdPerMonth);

  // 50,000 active scripts -> 49,000 overage * $0.02 = $980.00
  // 2,000,000 daily req -> 60M monthly -> 40M overage * $0.30 = $12.00
  // Total = $25 + $980 + $12 = $1,017.00
  const largeFleet = wfpReadiness("2026-12-25", {
    tenants: 60_000,
    active: 50_000,
    firstSeen: 250,
    dailyRequests: 2_000_000,
  });
  assert.equal(largeFleet.v, 1);
  assert.equal(largeFleet.signal_met, true);
  assert.equal(largeFleet.projected_monthly_requests, 60_000_000);
  assert.equal(largeFleet.projected_monthly_usd, 1_017);
});
