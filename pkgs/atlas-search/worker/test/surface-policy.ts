/**
 * Proposed four-surface policy for the #17146 live rollout.
 *
 * Keep this fixture aligned with the operator runbook. It deliberately
 * grants each surface only the corpus it owns or needs, and never raises
 * a service-side ceiling above the Worker pin (`personal`).
 */
export const SURFACE_POLICY = {
  openclaw: { ceiling: "shareable", corpora: ["agent-memory"] },
  opencode: { ceiling: "personal", corpora: ["repo-docs"] },
  openchamber: { ceiling: "personal", corpora: ["repo-docs"] },
  "muse-lane": { ceiling: "personal", corpora: ["fleet-memory", "zettelkasten"] },
} as const;

/** An identity with this corpus must be refused if the backend widens scope. */
export const OUT_OF_SCOPE_CORPUS = "research-reports";
