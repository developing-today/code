// Reference policy for a future versioned managed-relay grant. This module is
// deliberately not wired to existing calls, sessions or enrollment (#36467).
// Only authenticated authority records and a vetted operation registry may be
// supplied by a production adapter; no field here creates or changes a grant.
export type ManagedRelayProtocol = "native-api" | "mcp" | "acp" | "cli" | "browser-capability";

export interface DeclaredRelayOperation {
  protocol: ManagedRelayProtocol;
  operation: string;
  schemaVersion: string;
}

export interface ExistingRelayTarget extends DeclaredRelayOperation {
  hostId: string;
  sessionId: string;
  tenantId: string;
}

export interface VerifiedRelayAuthority {
  principalId: string;
  tenantId: string;
}

export interface VerifiedRelaySession {
  hostId: string;
  sessionId: string;
  tenantId: string;
  principalId: string;
}

export interface VerifiedRelayGrant extends ExistingRelayTarget {
  principalId: string;
  expiresAt: number;
  revoked: boolean;
}

const protocols: readonly ManagedRelayProtocol[] = ["native-api", "mcp", "acp", "cli", "browser-capability"];

// No wildcard, whitespace normalization, traversal, or concatenated matching.
// This reference contract accepts only canonical opaque identifier strings.
function exact(value: string): boolean {
  return typeof value === "string" && /^[A-Za-z0-9][A-Za-z0-9_.:-]{0,127}$/.test(value) && !value.includes("..");
}

function sameOperation(a: DeclaredRelayOperation, b: DeclaredRelayOperation): boolean {
  return a.protocol === b.protocol && a.operation === b.operation && a.schemaVersion === b.schemaVersion;
}

function sameSession(a: ExistingRelayTarget, b: VerifiedRelaySession): boolean {
  return a.hostId === b.hostId && a.sessionId === b.sessionId && a.tenantId === b.tenantId;
}

/**
 * Single-grant reference decision for an existing managed session.
 *
 * This is a pure policy oracle, not a runtime authorization entry point. The
 * protocol and operation must have a unique declaration at the requested
 * schema version. One unexpired, non-revoked exact grant must match every
 * target field and the verified principal/session. No grant composition,
 * implicit host selection, new session, or fallback protocol is possible.
 */
export function meetsExistingRelayGrantContract(
  authority: VerifiedRelayAuthority,
  session: VerifiedRelaySession,
  target: ExistingRelayTarget,
  declarations: readonly DeclaredRelayOperation[],
  grants: readonly VerifiedRelayGrant[],
  nowSec: number,
): boolean {
  if (!Number.isSafeInteger(nowSec) || nowSec < 0 || !protocols.includes(target.protocol)) return false;
  if (
    ![
      authority.principalId,
      authority.tenantId,
      target.hostId,
      target.sessionId,
      target.tenantId,
      target.operation,
      target.schemaVersion,
    ].every(exact)
  )
    return false;
  if (
    authority.tenantId !== target.tenantId ||
    session.principalId !== authority.principalId ||
    !sameSession(target, session)
  )
    return false;
  if (declarations.filter((entry) => sameOperation(target, entry)).length !== 1) return false;
  return grants.some(
    (grant) =>
      grant.revoked === false &&
      Number.isSafeInteger(grant.expiresAt) &&
      grant.expiresAt > nowSec &&
      grant.principalId === authority.principalId &&
      sameSession(target, grant) &&
      sameOperation(target, grant),
  );
}
