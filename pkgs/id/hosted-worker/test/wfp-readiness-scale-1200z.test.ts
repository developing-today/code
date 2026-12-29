// Scale cost-projection, rollup-delta, and signal-threshold tests for wfp-readiness (Refs #5199).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  dailyRequestDelta,
  parsePreviousRollup,
  WFP_ACTIVE_TENANT_SIGNAL,
  WFP_PRICING,
  WFP_READINESS_NAME,
  wfpReadiness,
} from "../src/wfp-readiness.ts";

test("WFP_PRICING and readiness constants match documented Dec 24, 2026 baseline", () => {
  assert.equal(WFP_READINESS_NAME, "wfp_readiness");
  assert.equal(WFP_ACTIVE_TENANT_SIGNAL, 25);
  assert.deepEqual(WFP_PRICING, {
    baseUsdPerMonth: 25,
    includedRequestsPerMonth: 20_000_000,
    usdPerMillionRequests: 0.3,
    includedScripts: 1_000,
    usdPerScript: 0.02,
  });
});

test("parsePreviousRollup accepts valid JSON objects and returns null for malformed or non-object values", () => {
  assert.deepEqual(parsePreviousRollup('{"day":"2026-12-25","requests":1200}'), {
    day: "2026-12-25",
    requests: 1200,
  });
  assert.equal(parsePreviousRollup(""), null);
  assert.equal(parsePreviousRollup(null), null);
  assert.equal(parsePreviousRollup(undefined), null);
  assert.equal(parsePreviousRollup(42), null);
  assert.equal(parsePreviousRollup("{bad json"), null);
  assert.equal(parsePreviousRollup("null"), null);
  assert.equal(parsePreviousRollup("123"), null);
  assert.equal(parsePreviousRollup('"text"'), null);
});

test("dailyRequestDelta averages across multi-day spans and rejects same-day, backwards, or non-finite inputs", () => {
  assert.equal(dailyRequestDelta({ day: "2026-12-25", requests: 1_000 }, "2026-12-26", 1_500), 500);
  assert.equal(dailyRequestDelta({ day: "2026-12-19", requests: 1_000 }, "2026-12-26", 8_000), 1_000);
  assert.equal(dailyRequestDelta({ day: "2026-12-25", requests: 1_000 }, "2026-12-26", 1_000), 0);

  // Leap-year boundary (2028-02-28 -> 2028-03-01 is 2 days).
  assert.equal(dailyRequestDelta({ day: "2028-02-28", requests: 100 }, "2028-03-01", 500), 200);

  // Same-day, backwards date, counter reset, missing fields, or non-finite values return null.
  assert.equal(dailyRequestDelta(null, "2026-12-26", 500), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-26", requests: 100 }, "2026-12-26", 500), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-27", requests: 100 }, "2026-12-26", 500), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-25", requests: 900 }, "2026-12-26", 500), null);
  assert.equal(dailyRequestDelta({ day: "not-a-date", requests: 100 }, "2026-12-26", 500), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-25", requests: Number.NaN }, "2026-12-26", 500), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-25", requests: 100 }, "2026-12-26", Number.POSITIVE_INFINITY), null);
});

test("wfpReadiness enforces exact active-tenant turn-on threshold and fleet-scale pricing tiers", () => {
  const below = wfpReadiness("2026-12-26", {
    tenants: 40,
    active: WFP_ACTIVE_TENANT_SIGNAL - 1,
    firstSeen: 3,
    dailyRequests: 10_000.4,
  });
  assert.equal(below.v, 1);
  assert.equal(below.signal_met, false);
  assert.equal(below.daily_requests, 10_000);
  assert.equal(below.projected_monthly_requests, 300_012);
  assert.equal(below.projected_monthly_usd, 25);

  const atSignal = wfpReadiness("2026-12-26", {
    tenants: 40,
    active: WFP_ACTIVE_TENANT_SIGNAL,
    firstSeen: 0,
    dailyRequests: 20_000_000 / 30,
  });
  assert.equal(atSignal.signal_met, true);
  assert.equal(atSignal.projected_monthly_requests, 20_000_000);
  assert.equal(atSignal.projected_monthly_usd, 25);

  // Request overage only: 21M monthly requests => 1M overage => +$0.30.
  const reqOverage = wfpReadiness("2026-12-26", {
    tenants: 100,
    active: 100,
    firstSeen: 0,
    dailyRequests: 700_000,
  });
  assert.equal(reqOverage.projected_monthly_requests, 21_000_000);
  assert.equal(reqOverage.projected_monthly_usd, 25.3);

  // Script overage only: 1,500 active tenants => 500 overage scripts => +$10.00.
  const scriptOverage = wfpReadiness("2026-12-26", {
    tenants: 2_000,
    active: 1_500,
    firstSeen: 50,
    dailyRequests: 100_000,
  });
  assert.equal(scriptOverage.projected_monthly_usd, 35);

  // Combined large-fleet scale: 5,000 active tenants (+4,000 scripts = $80),
  // 10M daily => 300M monthly (+280M requests = $84), total = $25 + $80 + $84 = $189.
  const fleetScale = wfpReadiness("2026-12-26", {
    tenants: 6_200,
    active: 5_000,
    firstSeen: 120,
    dailyRequests: 10_000_000,
  });
  assert.equal(fleetScale.projected_monthly_requests, 300_000_000);
  assert.equal(fleetScale.projected_monthly_usd, 189);
  assert.equal(fleetScale.signal_met, true);
});
