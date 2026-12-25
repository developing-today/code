import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  WFP_ACTIVE_TENANT_SIGNAL,
  WFP_PRICING,
  WFP_READINESS_NAME,
  dailyRequestDelta,
  parsePreviousRollup,
  wfpReadiness,
} from "../src/wfp-readiness.ts";

describe("wfp-readiness scale and rollup edge cases", () => {
  it("exposes stable pricing and signal constants", () => {
    assert.equal(WFP_READINESS_NAME, "wfp_readiness");
    assert.equal(WFP_ACTIVE_TENANT_SIGNAL, 25);
    assert.equal(WFP_PRICING.baseUsdPerMonth, 25);
    assert.equal(WFP_PRICING.includedRequestsPerMonth, 20_000_000);
    assert.equal(WFP_PRICING.usdPerMillionRequests, 0.3);
    assert.equal(WFP_PRICING.includedScripts, 1_000);
    assert.equal(WFP_PRICING.usdPerScript, 0.02);
  });

  it("keeps baseline pricing at $25/mo within included scripts and request tiers", () => {
    const atLimit = wfpReadiness("2026-12-25", {
      tenants: 1_000,
      active: 24,
      firstSeen: 10,
      dailyRequests: 666_666,
    });
    assert.equal(atLimit.projected_monthly_requests, 19_999_980);
    assert.equal(atLimit.projected_monthly_usd, 25);
    assert.equal(atLimit.signal_met, false);
  });

  it("flips signal_met at the exact active-tenant threshold", () => {
    const below = wfpReadiness("2026-12-25", {
      tenants: 100,
      active: WFP_ACTIVE_TENANT_SIGNAL - 1,
      firstSeen: 2,
      dailyRequests: 1_000,
    });
    const exact = wfpReadiness("2026-12-25", {
      tenants: 100,
      active: WFP_ACTIVE_TENANT_SIGNAL,
      firstSeen: 2,
      dailyRequests: 1_000,
    });
    assert.equal(below.signal_met, false);
    assert.equal(exact.signal_met, true);
  });

  it("prices combined high-scale script and request overages with two-decimal rounding", () => {
    // 5,000 tenants => 4,000 extra scripts * $0.02 = $80.00
    // 2,000,000 daily requests => 60,000,000 monthly => 40M extra * $0.30/M = $12.00
    // Total = $25 + $80 + $12 = $117.00
    const report = wfpReadiness("2026-12-25", {
      tenants: 5_000,
      active: 5_000,
      firstSeen: 40,
      dailyRequests: 2_000_000,
    });
    assert.equal(report.projected_monthly_requests, 60_000_000);
    assert.equal(report.projected_monthly_usd, 117);
    assert.equal(report.signal_met, true);

    // Fractional overage rounding check:
    // 1,001 tenants => 1 extra script = $0.02
    // 700,000 daily => 21,000,000 monthly => 1M extra = $0.30
    // Total = $25.32
    const fractional = wfpReadiness("2026-12-25", {
      tenants: 1_001,
      active: 1_001,
      firstSeen: 1,
      dailyRequests: 700_000,
    });
    assert.equal(fractional.projected_monthly_usd, 25.32);
  });

  it("computes multi-day dailyRequestDelta and rejects regressions or invalid windows", () => {
    assert.equal(
      dailyRequestDelta({ day: "2026-12-20", requests: 1_000 }, "2026-12-25", 6_000),
      1_000,
    );
    assert.equal(
      dailyRequestDelta({ day: "2026-12-24", requests: 5_000 }, "2026-12-25", 5_000),
      0,
    );
    // Same day or backward day ordering
    assert.equal(
      dailyRequestDelta({ day: "2026-12-25", requests: 1_000 }, "2026-12-25", 2_000),
      null,
    );
    assert.equal(
      dailyRequestDelta({ day: "2026-12-26", requests: 1_000 }, "2026-12-25", 2_000),
      null,
    );
    // Counter reset (negative delta)
    assert.equal(
      dailyRequestDelta({ day: "2026-12-24", requests: 10_000 }, "2026-12-25", 2_000),
      null,
    );
    // Non-finite or null previous
    assert.equal(dailyRequestDelta(null, "2026-12-25", 100), null);
    assert.equal(
      dailyRequestDelta({ day: "2026-12-24", requests: Number.NaN }, "2026-12-25", 100),
      null,
    );
    assert.equal(
      dailyRequestDelta({ day: "2026-12-24", requests: 100 }, "2026-12-25", Number.POSITIVE_INFINITY),
      null,
    );
  });

  it("parses previous rollup objects defensively across malformed inputs", () => {
    assert.equal(parsePreviousRollup(null), null);
    assert.equal(parsePreviousRollup(undefined), null);
    assert.equal(parsePreviousRollup("2026-12-24"), null);
    assert.equal(parsePreviousRollup(42), null);
    assert.equal(parsePreviousRollup(["2026-12-24", 100]), null);

    const parsed = parsePreviousRollup(JSON.stringify({ day: "2026-12-24", requests: 42_000 }));
    assert.deepEqual(parsed, { day: "2026-12-24", requests: 42_000 });
  });
});
