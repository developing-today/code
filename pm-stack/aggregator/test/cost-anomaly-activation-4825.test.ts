// #4825 activation slice: the production caller. Oracles: the opt-in
// gate (no loader unless PM_COST_ANOMALY_ENABLED is an explicit "1" /
// "true"), and the alert tick's own store boundary — what the enabled
// loader, built over the rollup-store reader and certified seams,
// causes runAlertTick to post, including the honest-silence case where
// the auxiliary seams are uncertified and every class suppresses.
import { describe, expect, test } from "bun:test";
import { runAlertTick, type AlertsStore, type NewIncident } from "../src/alerts.ts";
import type { Config } from "../src/config.ts";
import {
  buildCostAnomalyEvidenceLoader,
  costAnomalyEnabled,
  COST_ANOMALY_ENABLED_ENV,
  productionCostAnomalyEvidence,
} from "../src/cost-anomaly-activation.ts";
import type { SpendRollup } from "../src/spend-rollups.ts";

const tickConfig = {
  publicOrigin: "https://alerts.example.ts.net",
  alerts: { ackWindowMin: 30, tickMs: 60_000 },
} as Config;

const now = Date.parse("2026-11-19T12:00:00Z");
const spend: SpendRollup = {
  kind: "spend-rollup/v1",
  windowKind: "week",
  windowStart: "2026-11-09T00:00:00.000Z",
  windowEnd: "2026-11-16T00:00:00.000Z",
  scopeKind: "epic",
  scopeId: "example/code#4825",
  unit: "tokens",
  pool: "eco",
  value: 100,
  coverage: "complete",
  coverageStart: "2026-11-01",
  attributionVersion: "v1",
};
const windowFields = {
  windowKind: spend.windowKind,
  windowStart: spend.windowStart,
  windowEnd: spend.windowEnd,
  attributionVersion: spend.attributionVersion,
  coverage: spend.coverage,
};

function wiringStore() {
  const posted: NewIncident[] = [];
  const store = {
    listSubscriptions: async () => [],
    latestIncidentEventId: async () => 0,
    incidentEventsAfter: async () => [],
    pendingDeliveries: async () => [],
    pendingEscalations: async () => [],
    postIncident: async (incident: NewIncident) => {
      posted.push(incident);
      return { id: `incident-${posted.length}`, created: true };
    },
  };
  return { store: store as unknown as AlertsStore, posted };
}

describe("cost-anomaly activation gate (#4825)", () => {
  test("enabled only on an explicit opt-in", () => {
    expect(costAnomalyEnabled({})).toBe(false);
    expect(costAnomalyEnabled({ [COST_ANOMALY_ENABLED_ENV]: "0" })).toBe(false);
    expect(costAnomalyEnabled({ [COST_ANOMALY_ENABLED_ENV]: "false" })).toBe(false);
    expect(costAnomalyEnabled({ [COST_ANOMALY_ENABLED_ENV]: "yes" })).toBe(false);
    expect(costAnomalyEnabled({ [COST_ANOMALY_ENABLED_ENV]: "1" })).toBe(true);
    expect(costAnomalyEnabled({ [COST_ANOMALY_ENABLED_ENV]: "true" })).toBe(true);
    expect(costAnomalyEnabled({ [COST_ANOMALY_ENABLED_ENV]: " TRUE " })).toBe(true);
  });

  test("no production loader is built while the gate is off", () => {
    const loader = productionCostAnomalyEvidence({}, { readRollups: async () => [spend] });
    expect(loader).toBeUndefined();
  });
});

describe("cost-anomaly production loader (#4825)", () => {
  test("uncertified auxiliary seams suppress every class: the tick posts nothing", async () => {
    const loader = productionCostAnomalyEvidence(
      { [COST_ANOMALY_ENABLED_ENV]: "1" },
      { readRollups: async () => [spend] },
    );
    expect(loader).toBeDefined();
    const evidence = await loader!();
    // The producer still assembles the store-only evidence shapes;
    // suppression happens in the detector, not by hiding the data.
    expect(evidence.map((e) => e.kind)).toEqual(["burn-without-progress", "single-session-dominance"]);
    const { store, posted } = wiringStore();
    await runAlertTick(tickConfig, store, undefined, { now, costAnomalyEvidence: loader });
    expect(posted).toHaveLength(0);
  });

  test("a certified closure seam lets the burn warning through the production loader", async () => {
    const loader = buildCostAnomalyEvidenceLoader({
      readRollups: async () => [spend],
      closedChildren: (rollup) => ({
        ...windowFields,
        scopeKind: rollup.scopeKind,
        scopeId: rollup.scopeId,
        count: 0,
      }),
    });
    const { store, posted } = wiringStore();
    await runAlertTick(tickConfig, store, undefined, { now, costAnomalyEvidence: loader });
    expect(posted).toHaveLength(1);
    expect(posted[0].source).toBe("cost-anomaly");
    expect(posted[0].severity).toBe("warning");
    expect(posted[0].title).toContain("burn without progress");
  });

  test("certified closure + busiest-root seams post both store-fed warnings", async () => {
    const loader = buildCostAnomalyEvidenceLoader({
      readRollups: async () => [spend],
      closedChildren: (rollup) => ({
        ...windowFields,
        scopeKind: rollup.scopeKind,
        scopeId: rollup.scopeId,
        count: 0,
      }),
      busiestRoot: (rollup) => ({
        ...windowFields,
        scopeKind: rollup.scopeKind,
        scopeId: rollup.scopeId,
        pool: rollup.pool!,
        tokens: 80,
      }),
    });
    const { store, posted } = wiringStore();
    await runAlertTick(tickConfig, store, undefined, { now, costAnomalyEvidence: loader });
    expect(posted.map((p) => p.title)).toEqual([
      expect.stringContaining("burn without progress"),
      expect.stringContaining("single session dominance"),
    ]);
  });
});
