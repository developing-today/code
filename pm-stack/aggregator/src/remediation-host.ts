// Production host core for the #9989 remediation executor (#21729,
// unblocks #9990). remediation.ts stays pure and is the single gate:
// this host adds no second policy. It loads persisted state, asks
// decideRemediation, runs only an allowed catalogue action through
// the injected runner, records the attempt (verified flag from the
// runner), and persists. Refusals execute nothing and persist nothing
// new. Live wiring (server tick, real unit runner, state file) is the
// next slice on #21729; nothing here enables live remediation.
import {
  decideRemediation,
  deserializeState,
  emptyState,
  recordAttempt,
  serializeState,
  setInFlight,
  type ActionId,
  type FacetId,
  type RemediationDecision,
  type RemediationState,
} from "./remediation.ts";

export interface RemediationStore {
  read(): Promise<string | null>;
  write(raw: string): Promise<void>;
}
export type RemediationRunner = (facet: FacetId, action: ActionId) => Promise<{ verified: boolean }>;

export async function loadRemediationState(store: RemediationStore, now: number): Promise<RemediationState> {
  const raw = await store.read();
  return raw === null ? emptyState(now) : deserializeState(raw, now);
}

export async function runRemediation(
  deps: { store: RemediationStore; runner: RemediationRunner },
  req: { facet: FacetId; action: ActionId; incidentId: string; now: number; deployLocked: boolean },
): Promise<{ decision: RemediationDecision; state: RemediationState; executed: boolean }> {
  const state = await loadRemediationState(deps.store, req.now);
  const decision = decideRemediation(req.facet, req.action, state, req.now, req.deployLocked, req.incidentId);
  if (!decision.allowed) return { decision, state, executed: false };
  // Persist in-flight first: a crash mid-action must not look like
  // "nothing attempted" to the next tick.
  await deps.store.write(serializeState(setInFlight(state, req.facet, req.action, req.now)));
  let verified = false;
  try {
    verified = (await deps.runner(req.facet, req.action)).verified;
  } catch {
    verified = false;
  }
  const next = recordAttempt(state, req.facet, req.action, req.incidentId, req.now, { verified });
  await deps.store.write(serializeState(next));
  return { decision, state: next, executed: true };
}
