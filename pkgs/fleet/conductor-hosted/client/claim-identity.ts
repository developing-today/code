import { createHash } from "node:crypto";

export interface ConductorClaimIdentity {
  worker: string;
  lane: string;
  session_id: string;
}

/**
 * Resolve a queue identity for exactly one OpenCode conductor session.
 * The worker and lane are both session-scoped so a later session never
 * attempts to reuse a broker lane registered to an earlier worker. Keep
 * the original session id in the claim stamp; only the queue name uses a
 * compact digest.
 */
export function resolveConductorClaimIdentity(sessionId: string | undefined): ConductorClaimIdentity {
  const current = sessionId?.trim();
  if (!current || !/^ses_[A-Za-z0-9_-]{12,}$/.test(current)) {
    throw new Error("OPENCODE_SESSION_ID is required for a conductor queue claim");
  }
  const suffix = createHash("sha256").update(current, "utf8").digest("hex").slice(0, 24);
  const identity = `conductor-${suffix}`;
  return { worker: identity, lane: identity, session_id: current };
}
