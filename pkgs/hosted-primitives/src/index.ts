// Shared TypeScript primitives for the hosted Workers (G2 of #9085).
//
// One implementation of BLAKE3 (one-shot and streaming), canonical
// CBOR, and encoding helpers, imported by both `pkgs/id/hosted-worker`
// and `pkgs/fleet/hosted-worker`. Behaviour-preserving extraction:
// no wire formats change; the G1 shared fixtures remain the oracle.

export { Blake3Hasher, blake3 } from "./blake3.ts";
export {
  CborError,
  MAX_NESTING_DEPTH,
  decodeCanonical,
  encodeCanonical,
  validateRecord,
  type CborErrorCode,
  type CborValue,
  type RecordSpec,
} from "./canonical-cbor.ts";
export {
  base64ToBytes,
  base64UrlToBytes,
  bytesToBase64,
  bytesToBase64Url,
  bytesToHex,
  hexToBytes,
} from "./encoding.ts";
export {
  ALL_AUTHZ_SCOPES,
  ALL_AUTHZ_SCOPE_SET,
  FLEET_CANONICAL_SCOPES,
  ID_WORLD_CANONICAL_SCOPES,
  MAX_AUTHZ_SCOPES,
  MCPX_CANONICAL_SCOPES,
  PM_CANONICAL_SCOPES,
  TENANT_ID_RE,
  TENANT_SCOPE_PREFIX,
  WILDCARD_TENANT_SCOPE,
  capabilityCovers,
  createAuthPrincipal,
  deriveScopesFromToolPatterns,
  evaluateAuthz,
  expandLegacyRoleGrantScope,
  expandRoleScopes,
  extractTenants,
  formatTenantScope,
  hasTenantScope,
  isTenantScope,
  isValidTenantId,
  isWildcardTenantScope,
  mapIdCredentialScopeToCanonical,
  parseTenantScope,
  validateNoWildcardsForId,
  type AuthMethod,
  type AuthPrincipal,
  type AuthzAction,
  type AuthzDecision,
  type AuthzRole,
  type AuthzScope,
  type CreateAuthPrincipalInput,
  type FleetCanonicalScope,
  type IdCredentialScope,
  type IdWorldCanonicalScope,
  type McpxCanonicalScope,
  type PmCanonicalScope,
  type WildcardValidationResult,
} from "./authz.ts";
