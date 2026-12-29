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

test("parsePreviousRollup accepts JSON objects and returns null for malformed or non-object inputs", () => {
  assert.equal(WFP_READINESS_NAME, "wfp_readiness");
  assert.deepEqual(parsePreviousRollup('{"day":"2026-12-24","requests":1200}'), {
    day: "2026-12-24",
    requests: 1200,
  });
  assert.equal(parsePreviousRollup(""), null);
  assert.equal(parsePreviousRollup(null), null);
  assert.equal(parsePreviousRollup(42), null);
  assert.equal(parsePreviousRollup("not-json"), null);
  assert.equal(parsePreviousRollup("null"), null);
  assert.equal(parsePreviousRollup('"string"'), null);
});

test("dailyRequestDelta normalizes multi-day spans and rejects same-day or backwards counters", () => {
  assert.equal(dailyRequestDelta(null, "2026-12-25", 500), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-25", requests: 100 }, "2026-12-25", 500), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-26", requests: 100 }, "2026-12-25", 500), null);
  // Migrated binding counter reset returns null.
  assert.equal(dailyRequestDelta({ day: "2026-12-24", requests: 1_000 }, "2026-12-25", 200), null);
  // Single-day and 4-day spans normalize cleanly.
  assert.equal(dailyRequestDelta({ day: "2026-12-24", requests: 1_000 }, "2026-12-25", 1_750), 750);
  assert.equal(dailyRequestDelta({ day: "2026-12-21", requests: 1_000 }, "2026-12-25", 5_000), 1_000);
  // Zero delta is valid (active check is caller's > 0 comparison).
  assert.equal(dailyRequestDelta({ day: "2026-12-24", requests: 1_000 }, "2026-12-25", 1_000), 0);
});

test("wfpReadiness projects base, request-overage, script-overage, and turn-on signal accurately", () => {
  // Below active-tenant signal and within included quotas.
  const quiet = wfpReadiness("2026-12-25", {
    tenants: 40,
    active: WFP_ACTIVE_TENANT_SIGNAL - 1,
    firstSeen: 3,
    dailyRequests: 100_000,
  });
  assert.equal(quiet.v, 1);
  assert.equal(quiet.day, "2026-12-25");
  assert.equal(quiet.signal_met, false);
  assert.equal(quiet.projected_monthly_requests, 3_000_000);
  assert.equal(quiet.projected_monthly_usd, WFP_PRICING.baseUsdPerMonth);

  // Exactly at signal threshold.
  const threshold = wfpReadiness("2026-12-25", {
    tenants: 50,
    active: WFP_ACTIVE_TENANT_SIGNAL,
    firstSeen: 0,
    dailyRequests: 500_000,
  });
  assert.equal(threshold.signal_met, true);
  assert.equal(threshold.projected_monthly_usd, 25);

  // High-scale fleet: 1,500 active tenants (+500 scripts @ $0.02 = $10.00) and
  // 1,000,000 daily requests = 30M monthly (+10M overage @ $0.30/M = $3.00) -> $38.00/mo.
  const scaled = wfpReadiness("2026-12-25", {
    tenants: 2_000,
    active: 1_500,
    firstSeen: 25,
    dailyRequests: 1_000_000,
  });
  assert.equal(scaled.signal_met, true);
  assert.equal(scaled.projected_monthly_requests, 30_000_000);
  assert.equal(scaled.projected_monthly_usd, 38);
});
