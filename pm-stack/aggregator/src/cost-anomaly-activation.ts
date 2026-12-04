// #4825 activation slice: the production caller for the cost-anomaly
// detector. Every other piece already exists — the detector
// (cost-anomaly.ts), the alert-tick intake (alerts.ts
// AlertTickOptions.costAnomalyEvidence), the evidence producer
// (cost-anomaly-producer.ts) and the certified source seams
// (cost-anomaly-sources.ts, cost-anomaly-rollup-sources.ts) — but
// startAlertEngine never injected a loader, so in production the
// detector could only ever be fed by test fixtures.
//
// This module is the opt-in switch and the loader builder:
//
// - OFF by default. The loader exists only when PM_COST_ANOMALY_ENABLED
//   is "1" or "true" in the aggregator's environment. COST-ANOMALY.md
//   bars turning a producer on merely because the detector tests pass,
//   so enabling is a deliberate operator act, never a default.
// - When enabled, the loader runs the producer over the production
//   rollup store (server-wiring's spendRollupStore.readAll) on every
//   alert tick. The auxiliary certified seams (closure counts, busiest
//   root, source totals, charges, service activity) are injected only
//   when the caller supplies them; absent seams stay uncertified in
//   the producer, which suppresses those anomaly classes in the
//   detector — partial data never fabricates an anomaly (#4825 rules).
//   costAnomalyCensusSeams supplies the busiest-root and source-total
//   seams from the censuses spend ingestion records each tick, and
//   the closure-count seam from the closure censuses recorded in the
//   same store; charge activity is still absent, so that class
//   suppresses (see COST-ANOMALY.md).
import type { CostEvidence } from "./cost-anomaly.ts";
import type { CostAnomalyCensusStore } from "./cost-anomaly-census-store.ts";
import { loadCostAnomalyEvidence, type CostAnomalyProducerDeps } from "./cost-anomaly-producer.ts";
import {
  certifiedBusiestRoot,
  certifiedClosedChildren,
  certifiedSourceTotal,
} from "./cost-anomaly-rollup-sources.ts";

export const COST_ANOMALY_ENABLED_ENV = "PM_COST_ANOMALY_ENABLED";

/** True only for an explicit operator opt-in ("1" / "true"). */
export function costAnomalyEnabled(env: NodeJS.ProcessEnv = process.env): boolean {
  const value = env[COST_ANOMALY_ENABLED_ENV]?.trim().toLowerCase();
  return value === "1" || value === "true";
}

/** The alert-tick evidence loader over the given producer deps. */
export function buildCostAnomalyEvidenceLoader(deps: CostAnomalyProducerDeps): () => Promise<CostEvidence[]> {
  return () => loadCostAnomalyEvidence(deps);
}

/**
 * The production evidence loader, or undefined when the operator has
 * not opted in — undefined is the dormant state: startAlertEngine
 * passes it straight through, and the tick runs no detector step.
 */
export function productionCostAnomalyEvidence(
  env: NodeJS.ProcessEnv,
  deps: CostAnomalyProducerDeps,
): (() => Promise<CostEvidence[]>) | undefined {
  if (!costAnomalyEnabled(env)) return undefined;
  return buildCostAnomalyEvidenceLoader(deps);
}

/**
 * The busiest-root, source-total and closure-count seams over the
 * censuses in the store (spend ingestion records the first two each
 * tick; a GitHub-read caller records closure censuses). Each call
 * reads the store as it stands, so a window the latest tick recorded
 * answers on the next alert tick; a window with no census stays
 * null, which suppresses.
 */
export function costAnomalyCensusSeams(
  census: Pick<CostAnomalyCensusStore, "rootEntries" | "populationEntries" | "closureEntries">,
): Pick<CostAnomalyProducerDeps, "busiestRoot" | "sourceTotal" | "closedChildren"> {
  return {
    busiestRoot: (spend) => certifiedBusiestRoot(census.rootEntries())(spend),
    sourceTotal: (rollup) => certifiedSourceTotal(census.populationEntries())(rollup),
    closedChildren: (spend) => certifiedClosedChildren(census.closureEntries())(spend),
  };
}
