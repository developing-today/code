import type { AttentionView } from "../src/derive.ts";
import { attentionSections } from "../src/render.ts";
import type { TieredEntry } from "../src/model.ts";

export function session(sessionId: string, parentId?: string): TieredEntry {
  return {
    sessionId,
    parentId,
    title: sessionId,
    lastActivityAt: "2026-12-12T12:00:00Z",
    state: "stopped-for-question",
    order: 0,
    evidence: "Awaiting an answer",
    tier: "needs-drew",
    drewReason: "A user answer is needed",
  };
}

export function attentionView(all: TieredEntry[], drew = [all[0]!]): AttentionView {
  return {
    all,
    drew,
    orchestrator: [],
    drewExtra: [],
    orchestratorExtra: [],
    watchdog: [],
    expiredCount: 0,
    tierSource: { present: true, state: "live" },
  };
}

export function occurrenceHtml(all: TieredEntry[], drew = [all[0]!]) {
  return attentionSections(attentionView(all, drew), [], undefined, actionSurface);
}

export const actionSurface = { identities: [], commentOpts: { identities: [] } };
