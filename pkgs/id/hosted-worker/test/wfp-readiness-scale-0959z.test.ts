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

test("parsePreviousRollup returns null for empty, non-string, or malformed inputs", () => {
  assert.equal(parsePreviousRollup(null), null);
  assert.equal(parsePreviousRollup(undefined), null);
  assert.equal(parsePreviousRollup(""), null);
  assert.equal(parsePreviousRollup(123), null);
  assert.equal(parsePreviousRollup("{bad-json"), null);
  assert.equal(parsePreviousRollup("null"), null);
  assert.deepEqual(parsePreviousRollup('{"day":"2026-12-24","requests":500}'), {
    day: "2026-12-24",
    requests: 500,
  });
});

test("dailyRequestDelta handles multi-day intervals, same-day, and counter resets", () => {
  assert.equal(dailyRequestDelta(null, "2026-12-25", 100), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-25", requests: 50 }, "2026-12-25", 100), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-26", requests: 50 }, "2026-12-25", 100), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-24", requests: 200 }, "2026-12-25", 100), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-24", requests: 100 }, "2026-12-25", 250), 150);
  assert.equal(dailyRequestDelta({ day: "2026-12-20", requests: 100 }, "2026-12-25", 600), 100);
});

test("wfpReadiness computes base tier, overages, and active-tenant signal accurately", () => {
  assert.equal(WFP_READINESS_NAME, "wfp_readiness");
  assert.equal(WFP_ACTIVE_TENANT_SIGNAL, 25);

  const below = wfpReadiness("2026-12-25", {
    tenants: 30,
    active: 24,
    firstSeen: 6,
    dailyRequests: 100_000,
  });
  assert.equal(below.v, 1);
  assert.equal(below.signal_met, false);
  assert.equal(below.projected_monthly_requests, 3_000_000);
  assert.equal(below.projected_monthly_usd, WFP_PRICING.baseUsdPerMonth);

  const atThreshold = wfpReadiness("2026-12-25", {
    tenants: 50,
    active: 25,
    firstSeen: 5,
    dailyRequests: 500_000,
  });
  assert.equal(atThreshold.signal_met, true);
  assert.equal(atThreshold.projected_monthly_usd, WFP_PRICING.baseUsdPerMonth);

  // Overage: 30M monthly requests (10M over 20M = $3.00) + 1500 active scripts (500 over 1000 = $10.00)
  const overage = wfpReadiness("2026-12-25", {
    tenants: 2_000,
    active: 1_500,
    firstSeen: 10,
    dailyRequests: 1_000_000,
  });
  assert.equal(overage.signal_met, true);
  assert.equal(overage.projected_monthly_requests, 30_000_000);
  assert.equal(overage.projected_monthly_usd, 38);
});
