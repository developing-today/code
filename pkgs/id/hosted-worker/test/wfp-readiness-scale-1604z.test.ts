import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  WFP_ACTIVE_TENANT_SIGNAL,
  WFP_PRICING,
  WFP_READINESS_NAME,
  dailyRequestDelta,
  parsePreviousRollup,
  wfpReadiness,
} from "../src/wfp-readiness.ts";

describe("wfp-readiness fleet scale and cost-projection invariants (1604z)", () => {
  it("handles 2,500 tenant rollups including multi-day gaps, counter resets, and corrupt JSON", () => {
    assert.equal(WFP_READINESS_NAME, "wfp_readiness");
    assert.equal(WFP_ACTIVE_TENANT_SIGNAL, 25);

    let active = 0;
    let firstSeen = 0;
    let dailyRequests = 0;
    const today = "2026-12-25";

    for (let i = 0; i < 2_500; i++) {
      let rawPrev: unknown;
      let currentRequests = 0;

      if (i % 5 === 0) {
        rawPrev = i % 10 === 0 ? null : "";
        currentRequests = 1_000;
      } else if (i % 5 === 1) {
        rawPrev = i % 10 === 1 ? "{not-json" : "42";
        currentRequests = 500;
      } else if (i % 5 === 2) {
        rawPrev = JSON.stringify({ day: "2026-12-24", requests: 10_000 });
        currentRequests = 200;
      } else if (i % 5 === 3) {
        rawPrev = JSON.stringify({ day: "2026-12-23", requests: 1_000 });
        currentRequests = 1_600;
      } else {
        rawPrev = JSON.stringify({ day: "2026-12-24", requests: 5_000 });
        currentRequests = 6_000;
      }

      const prev = parsePreviousRollup(rawPrev);
      const delta = dailyRequestDelta(prev, today, currentRequests);
      if (delta === null) {
        firstSeen++;
      } else if (delta > 0) {
        active++;
        dailyRequests += delta;
      }
    }

    assert.equal(active, 1_000);
    assert.equal(firstSeen, 1_500);
    assert.equal(dailyRequests, 500 * 300 + 500 * 1_000);

    const report = wfpReadiness(today, { tenants: 2_500, active, firstSeen, dailyRequests });
    assert.equal(report.v, 1);
    assert.equal(report.day, today);
    assert.equal(report.tenants, 2_500);
    assert.equal(report.active_tenants, 1_000);
    assert.equal(report.first_seen, 1_500);
    assert.equal(report.daily_requests, 650_000);
    assert.equal(report.projected_monthly_requests, 19_500_000);
    assert.equal(report.projected_monthly_usd, WFP_PRICING.baseUsdPerMonth);
    assert.equal(report.signal_met, true);
  });

  it("rejects same-day, backwards-date, and non-finite deltas", () => {
    assert.equal(dailyRequestDelta({ day: "2026-12-25", requests: 100 }, "2026-12-25", 200), null);
    assert.equal(dailyRequestDelta({ day: "2026-12-26", requests: 100 }, "2026-12-25", 200), null);
    assert.equal(dailyRequestDelta({ day: "invalid-date", requests: 100 }, "2026-12-25", 200), null);
    assert.equal(dailyRequestDelta({ day: "2026-12-24", requests: 100 }, "2026-12-25", Number.NaN), null);
    assert.equal(dailyRequestDelta({ day: "2026-12-24", requests: 100 }, "2026-12-25", 100), 0);
  });

  it("computes exact request overage, script overage, and active-tenant signal boundary", () => {
    const belowSignal = wfpReadiness("2026-12-25", {
      tenants: 40,
      active: WFP_ACTIVE_TENANT_SIGNAL - 1,
      firstSeen: 16,
      dailyRequests: 10_000,
    });
    assert.equal(belowSignal.signal_met, false);
    assert.equal(belowSignal.projected_monthly_usd, 25);

    const atSignal = wfpReadiness("2026-12-25", {
      tenants: 40,
      active: WFP_ACTIVE_TENANT_SIGNAL,
      firstSeen: 15,
      dailyRequests: 10_000,
    });
    assert.equal(atSignal.signal_met, true);
    assert.equal(atSignal.projected_monthly_usd, 25);

    const overage = wfpReadiness("2026-12-25", {
      tenants: 1_800,
      active: 1_500,
      firstSeen: 300,
      dailyRequests: 1_000_000,
    });
    assert.equal(overage.projected_monthly_requests, 30_000_000);
    assert.equal(overage.projected_monthly_usd, 38);
    assert.equal(overage.signal_met, true);
  });
});
