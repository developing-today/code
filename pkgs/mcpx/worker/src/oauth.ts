import { LAUNCHPAD_CATALOG_SCOPE, LAUNCHPAD_CATALOG_TOOL } from "./launchpad-mcp";
import { ID_NAV_SCOPE, ID_NAV_TOOL } from "./id-mcp";
import { DEVICE_GRANT_TYPE, deviceTokenExchange } from "./device-auth";
import { consentOffer, defaultSelection, grantFromSelection, renderConsentHtml, type ConsentLevel } from "./consent";

// OAuth 2.1 authorization-server front for the mcpx
// Worker (#13657). Hosted MCP clients (Claude, ChatGPT) connect to
// https://mcpx.security.cab/mcp from their own servers, so they
// cannot pass a Cloudflare Access login at the /mcp door. This module
// gives the door the standard MCP authorization shape instead:
//
//   - discovery documents (RFC 9728 / RFC 8414) — public
//   - dynamic client registration (RFC 7591) — public
//   - /authorize — the one path still behind Cloudflare Access; only
//     the owner's Google identity gets in, and the Worker re-verifies
//     the Access JWT itself (signature, audience, email) before
//     rendering the approval page
//   - /token — authorization-code exchange with PKCE S256, plus
//     rotating refresh tokens
//
// State lives in the OAUTH_KV namespace. Authorization codes, access
// tokens and refresh tokens are stored under the SHA-256 of the
// presented value, never in the clear.

import { ALL_CANONICAL_SCOPES, isValidCanonicalCapability, isValidCanonicalScopeOrTenant } from "./upstream-registry";
import { exchangeManagedClient, readManagedEnabledTokenForm, type PmManagedAuthorityBinding } from "./managed-mcp";

export interface OAuthEnv {
  PM_MANAGED_AUTHORITY?: PmManagedAuthorityBinding;
  OAUTH_KV: KVNamespace;
  // Audience (AUD) of the Access application scoped to /authorize.
  ACCESS_AUD: string;
  // Access team domain hosting the JWKS, e.g.
  // "snowy-sun-58a9.cloudflareaccess.com".
  ACCESS_TEAM_DOMAIN: string;
}

export {
  ALLOWED_RESOURCES,
  ISSUER,
  KNOWN_HOSTS,
  RESOURCE,
  isAllowedResource,
  issuerForHost,
  resourceForHost,
} from "./hosts";
import { ALLOWED_RESOURCES, ISSUER, RESOURCE, isAllowedResource, issuerForHost, resourceForHost } from "./hosts";

function hostnameOf(requestUrl?: string | URL): string | null {
  if (requestUrl === undefined) return null;
  try {
    return new URL(requestUrl).hostname;
  } catch {
    return null;
  }
}
export const SCOPE = "mcpx";
export const SCOPES_SUPPORTED = ALL_CANONICAL_SCOPES;
export const OWNER_EMAIL = "drewrypope@gmail.com";

export const CODE_TTL_S = 600;
export const PENDING_TTL_S = 600;
export const MIN_ACCESS_TOKEN_TTL_S = 1;
export const ACCESS_TOKEN_TTL_S = 3600;
export const MAX_ACCESS_TOKEN_TTL_S = 24 * 3600;
export const REFRESH_TOKEN_TTL_S = 30 * 24 * 3600;
// Revocation and replay markers must outlive any refresh token in the family.
export const REVOCATION_TTL_S = REFRESH_TOKEN_TTL_S + 3600;
export const BOOTSTRAP_DEFAULT_TTL_S = 300;
export const BOOTSTRAP_MAX_TTL_S = 900;

interface ClientRecord {
  client_name?: string;
  redirect_uris: string[];
  grant_types: string[];
  response_types: string[];
  token_endpoint_auth_method: string;
  created_at: number;
}

export interface HostEnrollmentMetadata {
  enrollment_kind?: "host" | "client";
  hostname?: string;
  allow_as_host?: boolean;
  expected_capabilities?: string[];
  disallow_extra_capabilities?: boolean;
  auto_pools?: string[];
}

interface PendingRecord extends HostEnrollmentMetadata {
  client_id: string;
  redirect_uri: string;
  state?: string;
  scope: string;
  resource: string;
  code_challenge: string;
  seat: string;
  agent_id?: string;
  repos: string[];
  installations: string[];
  capabilities: string[];
  token_ttl_s: number;
}

interface CodeRecord extends HostEnrollmentMetadata {
  /** Set only by an Access-verified, explicitly approved catalog grant. */
  launchpad_owner_grant?: true;
  /** Set only by an Access-verified, explicitly approved id.nav grant. */
  id_owner_grant?: true;
  /** Unified namespace grants (backwards-compatible with legacy *_owner_grant flags). */
  namespace_grants?: string[];
  client_id: string;
  redirect_uri: string;
  code_challenge: string;
  scope: string;
  resource: string;
  seat: string;
  agent_id: string;
  repos: string[];
  installations: string[];
  capabilities: string[];
  family_id: string;
  token_ttl_s: number;
  exp: number;
}

export type EnrollmentMethod = "oauth-code" | "bootstrap" | "hosted-approval" | "admin-programmatic" | "gha-oidc";

export interface EnrollmentAuditRecord {
  agent_id: string;
  family_id: string;
  client_id: string;
  seat: string;
  method: EnrollmentMethod;
  authorized_by: string;
  authorized_at: number;
  resource: string;
  scope: string;
  repos: string[];
  installations: string[];
  capabilities: string[];
  token_ttl_s: number;
  secret_name?: string;
}

export interface TokenRecord extends HostEnrollmentMetadata {
  /** Set only by an Access-verified, explicitly approved catalog grant. */
  launchpad_owner_grant?: true;
  /** Set only by an Access-verified, explicitly approved id.nav grant. */
  id_owner_grant?: true;
  /** Unified namespace grants (backwards-compatible with legacy *_owner_grant flags). */
  namespace_grants?: string[];
  enrollment_method?: EnrollmentMethod;
  client_id: string;
  agent_id: string;
  seat: string;
  resource: string;
  scope: string;
  repos: string[];
  installations: string[];
  capabilities: string[];
  family_id: string;
  issued_at: number;
  expires_at: number;
  revoked_at?: number;
  token_ttl_s?: number;
  /** Full verified OIDC JWT claims (immutable, never caller-supplied). */
  oidc_claims?: Readonly<Record<string, unknown>>;
  /** Verified OIDC issuer URL (e.g. https://token.actions.githubusercontent.com). */
  oidc_issuer?: string;
  // Legacy pre-M4 field compatibility.
  exp?: number;
}

export interface AgentRecord extends HostEnrollmentMetadata {
  agent_id: string;
  status: "active" | "revoked";
  enrollment_method?: EnrollmentMethod;
  client_id: string;
  seat: string;
  repos: string[];
  installations: string[];
  capabilities: string[];
  scope: string;
  resource: string;
  family_id: string;
  created_at: number;
  revoked_at?: number;
  namespace_grants?: string[];
}

interface BootstrapRecord {
  /** Set only by an Access-verified, explicitly approved catalog grant. */
  launchpad_owner_grant?: true;
  /** Set only by an Access-verified, explicitly approved id.nav grant. */
  id_owner_grant?: true;
  /** Unified namespace grants (backwards-compatible with legacy *_owner_grant flags). */
  namespace_grants?: string[];
  client_id: string;
  agent_id: string;
  seat: string;
  repos: string[];
  installations: string[];
  capabilities: string[];
  scope: string;
  resource: string;
  family_id: string;
  token_ttl_s: number;
  issued_at: number;
  expires_at: number;
  used: boolean;
}

interface UsedMarker {
  family_id: string;
  agent_id?: string;
  client_id?: string;
  used_at: number;
}

interface RevokedMarker {
  revoked_at: number;
  agent_id?: string;
  family_id?: string;
  reason?: string;
}

export type AuthResult =
  | { ok: true; token: TokenRecord; tokenHash: string; source: "oauth" | "machine_bearer" }
  | { ok: false; reason: string; status: 401 | 403; error: "invalid_token" | "invalid_target" };

export function json(body: unknown, status = 200, extraHeaders?: Record<string, string>): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", ...extraHeaders },
  });
}

export function oauthError(error: string, description: string, status = 400): Response {
  return json({ error, error_description: description }, status, { "cache-control": "no-store" });
}

const encoder = new TextEncoder();

export function base64urlEncode(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
}

function base64urlDecode(value: string): Uint8Array {
  const padded = value
    .replaceAll("-", "+")
    .replaceAll("_", "/")
    .padEnd(Math.ceil(value.length / 4) * 4, "=");
  const binary = atob(padded);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

export async function sha256Hex(text: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", encoder.encode(text));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

async function sha256Base64url(text: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", encoder.encode(text));
  return base64urlEncode(new Uint8Array(digest));
}

export function randomToken(bytes = 32): string {
  return base64urlEncode(crypto.getRandomValues(new Uint8Array(bytes)));
}

export function randomHex(bytes = 16): string {
  return [...crypto.getRandomValues(new Uint8Array(bytes))].map((b) => b.toString(16).padStart(2, "0")).join("");
}

// Constant-time comparison for secret material. Length is not secret
// for a fixed-size bearer, so a length mismatch returns early.
export function timingSafeEqual(a: string, b: string): boolean {
  const ab = encoder.encode(a);
  const bb = encoder.encode(b);
  if (ab.length !== bb.length) return false;
  let diff = 0;
  for (let i = 0; i < ab.length; i++) diff |= ab[i] ^ bb[i];
  return diff === 0;
}

export function escapeHtml(text: string): string {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

// ---------------------------------------------------------------------------
// Grant & RFC 8707 parameter validators (F18, F19, F22).

const SUPPORTED_SCOPE_SET = new Set<string>(SCOPES_SUPPORTED);
const REPO_PATTERN = /^[A-Za-z0-9._-]+\/[A-Za-z0-9._-]+$/;
const INSTALLATION_PATTERN = /^[A-Za-z0-9._-]{1,64}$/;
const AGENT_ID_PATTERN = /^agt_[A-Za-z0-9_-]{6,64}$/;
const CAPABILITY_NS_PATTERN = /^ns:[A-Za-z0-9_-]{1,64}$/;
const CAPABILITY_FLEET_PATTERN = /^fleet(?:\.[A-Za-z0-9_]+)*(?:\.\*)?$/;
const CONTROL_CHARS = /[\x00-\x1f\x7f]/;

export function validateResource(
  raw: string | null | undefined,
): { ok: true; resource: string } | { ok: false; error: string } {
  if (raw === null || raw === undefined || raw === "") {
    return { ok: true, resource: RESOURCE };
  }
  if (raw.includes("?") || raw.includes("#")) {
    return { ok: false, error: "resource must not include query or fragment components" };
  }
  if (!isAllowedResource(raw)) {
    return {
      ok: false,
      error: `unsupported resource audience; expected one of ${ALLOWED_RESOURCES.map((r) => `"${r}"`).join(", ")}`,
    };
  }
  return { ok: true, resource: raw };
}

export function validateScopes(
  raw: string | null | undefined,
  defaultToMcpx = true,
): { ok: true; scopes: string[]; scope: string } | { ok: false; error: string } {
  if (raw === null || raw === undefined) {
    if (defaultToMcpx) return { ok: true, scopes: [SCOPE], scope: SCOPE };
    return { ok: false, error: "scope is required" };
  }
  if (CONTROL_CHARS.test(raw)) {
    return { ok: false, error: "scope must not contain control characters" };
  }
  if (raw.trim() === "") {
    if (defaultToMcpx) return { ok: true, scopes: [SCOPE], scope: SCOPE };
    return { ok: false, error: "scope is required" };
  }
  const seen = new Set<string>();
  const scopes: string[] = [];
  for (const part of raw.trim().split(/ +/)) {
    if (!part) continue;
    if (part.includes("*") || !isValidCanonicalScopeOrTenant(part)) {
      return { ok: false, error: `unsupported scope "${part}"` };
    }
    if (!seen.has(part)) {
      seen.add(part);
      scopes.push(part);
    }
  }
  if (scopes.length === 0) {
    return defaultToMcpx
      ? { ok: true, scopes: [SCOPE], scope: SCOPE }
      : { ok: false, error: "scope must not be empty" };
  }
  return { ok: true, scopes, scope: scopes.join(" ") };
}

function parseListInput(raw: unknown): { ok: true; items: string[] } | { ok: false; error: string } {
  if (raw === null || raw === undefined || raw === "") {
    return { ok: true, items: [] };
  }
  let rawItems: unknown[];
  if (Array.isArray(raw)) {
    rawItems = raw;
  } else if (typeof raw === "string") {
    rawItems = raw.split(/[,\s]+/);
  } else {
    return { ok: false, error: "expected string array or comma-separated string" };
  }
  const seen = new Set<string>();
  const items: string[] = [];
  for (const entry of rawItems) {
    if (typeof entry !== "string") return { ok: false, error: "list entries must be strings" };
    const trimmed = entry.trim();
    if (!trimmed) continue;
    if (!seen.has(trimmed)) {
      seen.add(trimmed);
      items.push(trimmed);
    }
  }
  return { ok: true, items };
}

export function validateRepos(raw: unknown): { ok: true; repos: string[] } | { ok: false; error: string } {
  const parsed = parseListInput(raw);
  if (!parsed.ok) return { ok: false, error: `invalid repos: ${parsed.error}` };
  if (parsed.items.length > 50) return { ok: false, error: "repos list exceeds maximum of 50 entries" };
  for (const repo of parsed.items) {
    if (repo.includes("*") || repo.includes("..") || !REPO_PATTERN.test(repo)) {
      return { ok: false, error: `invalid repo "${repo}"; expected exact owner/repo without wildcards` };
    }
  }
  return { ok: true, repos: parsed.items };
}

export function validateInstallations(
  raw: unknown,
): { ok: true; installations: string[] } | { ok: false; error: string } {
  const parsed = parseListInput(raw);
  if (!parsed.ok) return { ok: false, error: `invalid installations: ${parsed.error}` };
  if (parsed.items.length > 50) return { ok: false, error: "installations list exceeds maximum of 50 entries" };
  for (const id of parsed.items) {
    if (id.includes("*") || !INSTALLATION_PATTERN.test(id)) {
      return { ok: false, error: `invalid installation id "${id}"` };
    }
  }
  return { ok: true, installations: parsed.items };
}

function isValidCapability(cap: string): boolean {
  return isValidCanonicalCapability(cap);
}

export function hasLaunchpadGrantPair(scope: string, capabilities: readonly string[]): boolean {
  return scope.split(/\s+/).includes(LAUNCHPAD_CATALOG_SCOPE) && capabilities.includes(LAUNCHPAD_CATALOG_TOOL);
}

export function hasMismatchedLaunchpadGrant(scope: string, capabilities: readonly string[]): boolean {
  return scope.split(/\s+/).includes(LAUNCHPAD_CATALOG_SCOPE) !== capabilities.includes(LAUNCHPAD_CATALOG_TOOL);
}

export function hasIdGrantPair(scope: string, capabilities: readonly string[]): boolean {
  return scope.split(/\s+/).includes(ID_NAV_SCOPE) && capabilities.includes(ID_NAV_TOOL);
}

export function hasMismatchedIdGrant(scope: string, capabilities: readonly string[]): boolean {
  return scope.split(/\s+/).includes(ID_NAV_SCOPE) !== capabilities.includes(ID_NAV_TOOL);
}

/**
 * Exact scope<->tool pairs (Launchpad catalog, ID nav): owner grants
 * require BOTH halves, explicitly approved.
 *
 * Standard OAuth/MCP clients request scopes from discovery metadata and
 * never send mcpx's custom `capabilities` parameter, so a client asking
 * for `launchpad:catalog:read` arrived with no capability and the
 * authorize page dead-ended before consent ("Launchpad requires both
 * its exact catalog scope and tool capability.") with no way to choose.
 * The consent page now offers each requested pair as a plain-words
 * checkbox: ticked completes the pair, unticked strips both halves.
 * Programmatic paths (bootstrap mint, admin enroll, device) stay
 * strict — their callers can send both halves explicitly.
 */
export const EXACT_GRANT_PAIRS = [
  {
    scope: LAUNCHPAD_CATALOG_SCOPE,
    tool: LAUNCHPAD_CATALOG_TOOL,
    field: "include_launchpad_catalog",
    label: "Search the Launchpad app catalog as you",
  },
  {
    scope: ID_NAV_SCOPE,
    tool: ID_NAV_TOOL,
    field: "include_id_nav",
    label: "Navigate the ID graph as you",
  },
] as const;

export function completeExactGrantPairs(
  scope: string,
  capabilities: readonly string[],
): { scope: string; capabilities: string[] } {
  const scopes = scope.split(/\s+/).filter(Boolean);
  const caps = [...capabilities];
  for (const pair of EXACT_GRANT_PAIRS) {
    if (scopes.includes(pair.scope) && !caps.includes(pair.tool)) caps.push(pair.tool);
    if (caps.includes(pair.tool) && !scopes.includes(pair.scope)) scopes.push(pair.scope);
  }
  return { scope: scopes.join(" "), capabilities: caps };
}

/** Remove one exact pair (both halves) from a grant. */
export function stripExactGrantPair(
  scope: string,
  capabilities: readonly string[],
  pair: (typeof EXACT_GRANT_PAIRS)[number],
): { scope: string; capabilities: string[] } {
  return {
    scope: scope
      .split(/\s+/)
      .filter((item) => item && item !== pair.scope)
      .join(" "),
    capabilities: capabilities.filter((cap) => cap !== pair.tool),
  };
}

/** True when either half of an exact pair is present in the request. */
export function exactPairRequested(
  scope: string,
  capabilities: readonly string[],
  pair: (typeof EXACT_GRANT_PAIRS)[number],
): boolean {
  return scope.split(/\s+/).includes(pair.scope) || capabilities.includes(pair.tool);
}

export function validateCapabilities(
  raw: unknown,
): { ok: true; capabilities: string[] } | { ok: false; error: string } {
  const parsed = parseListInput(raw);
  if (!parsed.ok) return { ok: false, error: `invalid capabilities: ${parsed.error}` };
  if (parsed.items.length > 100) return { ok: false, error: "capabilities list exceeds maximum of 100 entries" };
  for (const cap of parsed.items) {
    if (!isValidCapability(cap)) {
      return { ok: false, error: `invalid or unsupported capability "${cap}"` };
    }
  }
  return { ok: true, capabilities: parsed.items };
}

export function validateSeat(
  raw: unknown,
  fallback: string,
  required = false,
): { ok: true; seat: string } | { ok: false; error: string } {
  if (raw === null || raw === undefined || raw === "") {
    if (required) return { ok: false, error: "seat is required" };
    return { ok: true, seat: fallback.slice(0, 128) || "oauth-client" };
  }
  if (typeof raw !== "string") return { ok: false, error: "seat must be a string" };
  const trimmed = raw.trim();
  if (!trimmed) {
    if (required) return { ok: false, error: "seat must not be empty" };
    return { ok: true, seat: fallback.slice(0, 128) || "oauth-client" };
  }
  if (trimmed.length > 128 || CONTROL_CHARS.test(trimmed)) {
    return { ok: false, error: "seat must be at most 128 printable characters" };
  }
  return { ok: true, seat: trimmed };
}

export function validateAgentId(
  raw: unknown,
): { ok: true; agent_id: string | undefined } | { ok: false; error: string } {
  if (raw === null || raw === undefined || raw === "") {
    return { ok: true, agent_id: undefined };
  }
  if (typeof raw !== "string" || !AGENT_ID_PATTERN.test(raw)) {
    return { ok: false, error: 'agent_id must match "agt_<6..64 id chars>"' };
  }
  return { ok: true, agent_id: raw };
}

export function validateTtlSeconds(
  raw: unknown,
  defaultTtl: number,
  maxTtl: number,
): { ok: true; ttl: number } | { ok: false; error: string } {
  if (raw === null || raw === undefined || raw === "") {
    return { ok: true, ttl: defaultTtl };
  }
  let parsed: number;
  if (typeof raw === "number") {
    parsed = raw;
  } else if (typeof raw === "string" && /^\d+$/.test(raw.trim())) {
    parsed = Number(raw.trim());
  } else {
    return { ok: false, error: "ttl_seconds must be a positive integer" };
  }
  if (!Number.isSafeInteger(parsed) || parsed <= 0) {
    return { ok: false, error: "ttl_seconds must be a positive integer" };
  }
  return { ok: true, ttl: Math.min(parsed, maxTtl) };
}

export function parseOptionalBooleanFlag(
  raw: unknown,
  fieldName: string,
): { ok: true; value: boolean | undefined; provided: boolean } | { ok: false; error: string } {
  if (raw === undefined || raw === null || raw === "") {
    return { ok: true, value: undefined, provided: false };
  }
  if (typeof raw === "boolean") {
    return { ok: true, value: raw, provided: true };
  }
  if (typeof raw === "string") {
    if (CONTROL_CHARS.test(raw)) {
      return { ok: false, error: `${fieldName} must be a boolean` };
    }
    const lower = raw.trim().toLowerCase();
    if (!lower) return { ok: true, value: undefined, provided: false };
    if (lower === "true" || lower === "1" || lower === "yes" || lower === "on") {
      return { ok: true, value: true, provided: true };
    }
    if (lower === "false" || lower === "0" || lower === "no" || lower === "off") {
      return { ok: true, value: false, provided: true };
    }
  }
  return { ok: false, error: `${fieldName} must be a boolean` };
}

export function validateHostStringList(
  raw: unknown,
  fieldName: string,
  maxItems: number,
  options?: { allowEmptyStringClear?: boolean },
): { ok: true; value: string[] | undefined; provided: boolean } | { ok: false; error: string } {
  if (raw === undefined || raw === null) {
    return { ok: true, value: undefined, provided: false };
  }
  let rawEntries: unknown[];
  if (Array.isArray(raw)) {
    rawEntries = raw;
  } else if (typeof raw === "string") {
    if (CONTROL_CHARS.test(raw)) {
      return { ok: false, error: `${fieldName} entries must be 1..64 printable characters` };
    }
    const trimmed = raw.trim();
    if (!trimmed) {
      return options?.allowEmptyStringClear
        ? { ok: true, value: [], provided: true }
        : { ok: true, value: undefined, provided: false };
    }
    rawEntries = trimmed.split(/[, ]+/);
  } else {
    return { ok: false, error: `${fieldName} must be an array of strings or comma-separated string` };
  }

  const seen = new Set<string>();
  const items: string[] = [];
  for (const entry of rawEntries) {
    if (typeof entry !== "string") {
      return { ok: false, error: `${fieldName} entries must be strings` };
    }
    if (CONTROL_CHARS.test(entry)) {
      return { ok: false, error: `${fieldName} entries must be 1..64 printable characters` };
    }
    const trimmed = entry.trim();
    if (!trimmed) continue;
    if (trimmed.length > 64) {
      return { ok: false, error: `${fieldName} entries must be 1..64 printable characters` };
    }
    if (!seen.has(trimmed)) {
      seen.add(trimmed);
      items.push(trimmed);
    }
  }
  if (items.length > maxItems) {
    return { ok: false, error: `${fieldName} exceeds maximum of ${maxItems} entries` };
  }
  return { ok: true, value: items, provided: true };
}

export function validateHostEnrollmentMetadata(input: {
  enrollment_kind?: unknown;
  hostname?: unknown;
  allow_as_host?: unknown;
  expected_capabilities?: unknown;
  disallow_extra_capabilities?: unknown;
  auto_pools?: unknown;
}): { ok: true; metadata: HostEnrollmentMetadata } | { ok: false; error: string } {
  let enrollmentKind: "host" | "client" | undefined;
  if (input.enrollment_kind !== undefined && input.enrollment_kind !== null && input.enrollment_kind !== "") {
    if (input.enrollment_kind !== "host" && input.enrollment_kind !== "client") {
      return { ok: false, error: 'enrollment_kind must be "host" or "client"' };
    }
    enrollmentKind = input.enrollment_kind;
  }

  let hostname: string | undefined;
  if (input.hostname !== undefined && input.hostname !== null && input.hostname !== "") {
    if (typeof input.hostname !== "string") {
      return { ok: false, error: "hostname must be a string" };
    }
    if (CONTROL_CHARS.test(input.hostname)) {
      return { ok: false, error: "hostname must be 1..128 printable characters" };
    }
    const trimmed = input.hostname.trim();
    if (!trimmed || trimmed.length > 128) {
      return { ok: false, error: "hostname must be 1..128 printable characters" };
    }
    hostname = trimmed;
  }

  const allowAsHostRes = parseOptionalBooleanFlag(input.allow_as_host, "allow_as_host");
  if (!allowAsHostRes.ok) return allowAsHostRes;
  if (enrollmentKind === "host" && allowAsHostRes.value === false) {
    return { ok: false, error: 'enrollment_kind="host" conflicts with allow_as_host=false' };
  }
  const allowAsHost = allowAsHostRes.provided ? allowAsHostRes.value : enrollmentKind === "host" ? true : undefined;

  const expectedCapsRes = validateHostStringList(input.expected_capabilities, "expected_capabilities", 32);
  if (!expectedCapsRes.ok) return expectedCapsRes;

  const disallowExtraRes = parseOptionalBooleanFlag(input.disallow_extra_capabilities, "disallow_extra_capabilities");
  if (!disallowExtraRes.ok) return disallowExtraRes;

  const autoPoolsRes = validateHostStringList(input.auto_pools, "auto_pools", 16);
  if (!autoPoolsRes.ok) return autoPoolsRes;

  const metadata: HostEnrollmentMetadata = {
    ...(enrollmentKind !== undefined ? { enrollment_kind: enrollmentKind } : {}),
    ...(hostname !== undefined ? { hostname } : {}),
    ...(allowAsHost !== undefined ? { allow_as_host: allowAsHost } : {}),
    ...(expectedCapsRes.value && expectedCapsRes.value.length > 0
      ? { expected_capabilities: expectedCapsRes.value }
      : {}),
    ...(disallowExtraRes.value !== undefined ? { disallow_extra_capabilities: disallowExtraRes.value } : {}),
    ...(autoPoolsRes.value && autoPoolsRes.value.length > 0 ? { auto_pools: autoPoolsRes.value } : {}),
  };
  return { ok: true, metadata };
}

export function pickHostEnrollmentMetadata(source: HostEnrollmentMetadata | undefined): HostEnrollmentMetadata {
  if (!source) return {};
  return {
    ...(source.enrollment_kind !== undefined ? { enrollment_kind: source.enrollment_kind } : {}),
    ...(source.hostname !== undefined ? { hostname: source.hostname } : {}),
    ...(source.allow_as_host !== undefined ? { allow_as_host: source.allow_as_host } : {}),
    ...(source.expected_capabilities !== undefined ? { expected_capabilities: source.expected_capabilities } : {}),
    ...(source.disallow_extra_capabilities !== undefined
      ? { disallow_extra_capabilities: source.disallow_extra_capabilities }
      : {}),
    ...(source.auto_pools !== undefined ? { auto_pools: source.auto_pools } : {}),
  };
}

export function renderHostEnrollmentHtmlRows(meta: HostEnrollmentMetadata): string {
  const rows: string[] = [];
  if (meta.enrollment_kind !== undefined) {
    rows.push(`  <dt><strong>Enrollment kind</strong></dt><dd><code>${escapeHtml(meta.enrollment_kind)}</code></dd>`);
  }
  if (meta.hostname !== undefined) {
    rows.push(`  <dt><strong>Hostname</strong></dt><dd><code>${escapeHtml(meta.hostname)}</code></dd>`);
  }
  if (meta.allow_as_host !== undefined) {
    rows.push(`  <dt><strong>Allow as host</strong></dt><dd>${meta.allow_as_host ? "yes" : "no"}</dd>`);
  }
  if (meta.expected_capabilities !== undefined) {
    const capDisplay = meta.expected_capabilities.length > 0 ? meta.expected_capabilities.join(", ") : "none";
    rows.push(`  <dt><strong>Expected capabilities</strong></dt><dd><code>${escapeHtml(capDisplay)}</code></dd>`);
  }
  if (meta.disallow_extra_capabilities !== undefined) {
    rows.push(
      `  <dt><strong>Disallow extra capabilities</strong></dt><dd>${meta.disallow_extra_capabilities ? "yes" : "no"}</dd>`,
    );
  }
  if (meta.auto_pools !== undefined) {
    const poolDisplay = meta.auto_pools.length > 0 ? meta.auto_pools.join(", ") : "none";
    rows.push(`  <dt><strong>Auto pools</strong></dt><dd><code>${escapeHtml(poolDisplay)}</code></dd>`);
  }
  return rows.length > 0 ? `\n${rows.join("\n")}` : "";
}

// ---------------------------------------------------------------------------
// Discovery (RFC 9728 / RFC 8414)

export function protectedResourceMetadata(requestUrl?: string | URL): Response {
  // RFC 9728: `resource` must equal the MCP URL the client entered,
  // so answer host-relative for the known hosts — issuer included,
  // so the whole CIMD/DCR flow stays on the entered host.
  const hostname = hostnameOf(requestUrl);
  return json({
    resource: resourceForHost(hostname),
    authorization_servers: [issuerForHost(hostname)],
    bearer_methods_supported: ["header"],
    scopes_supported: [...SCOPES_SUPPORTED],
  });
}

export function authorizationServerMetadata(hasManaged = false, requestUrl?: string | URL): Response {
  const issuer = issuerForHost(hostnameOf(requestUrl));
  const grantTypes = ["authorization_code", "refresh_token", "urn:ietf:params:oauth:grant-type:device_code"];
  if (hasManaged) grantTypes.push("client_credentials");
  return json({
    issuer,
    authorization_endpoint: `${issuer}/authorize`,
    device_authorization_endpoint: `${issuer}/oauth/device_authorization`,
    token_endpoint: `${issuer}/token`,
    registration_endpoint: `${issuer}/register`,
    revocation_endpoint: `${issuer}/revoke`,
    revocation_endpoint_auth_methods_supported: ["none"],
    response_types_supported: ["code"],
    grant_types_supported: grantTypes,
    code_challenge_methods_supported: ["S256"],
    token_endpoint_auth_methods_supported: hasManaged
      ? ["none", "client_secret_basic", "client_secret_post"]
      : ["none"],
    client_id_metadata_document_supported: true,
    // RFC 9207: authorize redirects (approve and deny) carry `iss`.
    authorization_response_iss_parameter_supported: true,
    scopes_supported: [...SCOPES_SUPPORTED],
    resource: resourceForHost(hostnameOf(requestUrl)),
    service_documentation: "https://github.com/developing-today/code/issues/32235",
  });
}

// ---------------------------------------------------------------------------
// Dynamic client registration (RFC 7591)

function isRegistrableRedirectUri(value: string): boolean {
  let url: URL;
  try {
    url = new URL(value);
  } catch {
    return false;
  }
  if (url.protocol === "https:") return true;
  // Loopback http is allowed for native / desktop clients (RFC 8252).
  if (url.protocol === "http:") {
    return url.hostname === "localhost" || url.hostname === "127.0.0.1" || url.hostname === "[::1]";
  }
  return false;
}

export async function registerClient(request: Request, env: OAuthEnv): Promise<Response> {
  let body: Record<string, unknown>;
  try {
    body = (await request.json()) as Record<string, unknown>;
  } catch {
    return oauthError("invalid_client_metadata", "request body must be a JSON object");
  }
  if (body === null || typeof body !== "object" || Array.isArray(body)) {
    return oauthError("invalid_client_metadata", "request body must be a JSON object");
  }

  const redirectUris = body.redirect_uris;
  if (
    !Array.isArray(redirectUris) ||
    redirectUris.length === 0 ||
    !redirectUris.every((u) => typeof u === "string" && isRegistrableRedirectUri(u))
  ) {
    return oauthError(
      "invalid_redirect_uri",
      "redirect_uris must be a non-empty array of absolute https (or loopback http) URIs",
    );
  }
  if (body.token_endpoint_auth_method !== undefined && body.token_endpoint_auth_method !== "none") {
    return oauthError("invalid_client_metadata", 'only token_endpoint_auth_method "none" (public client) is supported');
  }
  const grantTypes = Array.isArray(body.grant_types)
    ? body.grant_types.filter((g) => typeof g === "string")
    : ["authorization_code"];
  const responseTypes = Array.isArray(body.response_types)
    ? body.response_types.filter((g) => typeof g === "string")
    : ["code"];
  const clientName = typeof body.client_name === "string" ? body.client_name : undefined;

  const clientId = randomHex(16);
  const record: ClientRecord = {
    client_name: clientName,
    redirect_uris: redirectUris as string[],
    grant_types: grantTypes as string[],
    response_types: responseTypes as string[],
    token_endpoint_auth_method: "none",
    created_at: Math.floor(Date.now() / 1000),
  };
  await env.OAUTH_KV.put(`client:${clientId}`, JSON.stringify(record));

  return json(
    {
      client_id: clientId,
      client_id_issued_at: record.created_at,
      client_name: clientName,
      redirect_uris: record.redirect_uris,
      grant_types: record.grant_types,
      response_types: record.response_types,
      token_endpoint_auth_method: "none",
    },
    201,
  );
}

const CIMD_CACHE_TTL_S = 300;
const CIMD_FETCH_TIMEOUT_MS = 4_000;
const CIMD_MAX_BODY_BYTES = 16 * 1024;

function isPrivateOrLoopbackHost(hostname: string): boolean {
  const lower = hostname.toLowerCase().replace(/^\[|\]$/g, "");
  if (lower === "localhost" || lower.endsWith(".localhost") || lower.endsWith(".local")) return true;
  if (lower === "::1" || lower === "0:0:0:0:0:0:0:1" || lower === "::") return true;
  // IPv6 unique-local / link-local
  if (/^(fc|fd|fe80)/i.test(lower)) return true;
  // IPv4 literal checks
  const ipv4 = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(lower);
  if (ipv4) {
    const [a, b] = [Number(ipv4[1]), Number(ipv4[2])];
    if (a === 10 || a === 127 || a === 0) return true;
    if (a === 169 && b === 254) return true;
    if (a === 172 && b >= 16 && b <= 31) return true;
    if (a === 192 && b === 168) return true;
    if (a === 100 && b >= 64 && b <= 127) return true;
  }
  return false;
}

function parseCimdUrl(clientId: string): URL | null {
  if (!clientId.startsWith("https://")) return null;
  let url: URL;
  try {
    url = new URL(clientId);
  } catch {
    return null;
  }
  if (url.protocol !== "https:") return null;
  if (url.username || url.password) return null;
  if (url.hash) return null;
  if (!url.pathname || url.pathname === "/") return null;
  if (isPrivateOrLoopbackHost(url.hostname)) return null;
  return url;
}

export async function resolveClientRecord(
  env: OAuthEnv,
  clientId: string | null,
  fetchImpl: typeof fetch = fetch,
): Promise<ClientRecord | null> {
  if (!clientId) return null;
  const stored = await env.OAUTH_KV.get<ClientRecord>(`client:${clientId}`, "json");
  if (stored) return stored;

  const url = parseCimdUrl(clientId);
  if (!url) return null;

  const cacheKey = `cimd:${await sha256Hex(clientId)}`;
  const cached = await env.OAUTH_KV.get<ClientRecord>(cacheKey, "json");
  if (cached) return cached;

  let res: Response;
  try {
    res = await fetchImpl(url.toString(), {
      method: "GET",
      redirect: "manual",
      headers: { accept: "application/json" },
      signal: AbortSignal.timeout(CIMD_FETCH_TIMEOUT_MS),
    });
  } catch {
    return null;
  }
  if (res.status < 200 || res.status >= 300) return null;

  const contentLength = res.headers.get("content-length");
  if (contentLength && Number(contentLength) > CIMD_MAX_BODY_BYTES) return null;

  let rawText: string;
  try {
    rawText = await res.text();
  } catch {
    return null;
  }
  if (new TextEncoder().encode(rawText).byteLength > CIMD_MAX_BODY_BYTES) return null;

  let doc: Record<string, unknown>;
  try {
    doc = JSON.parse(rawText) as Record<string, unknown>;
  } catch {
    return null;
  }
  if (!doc || typeof doc !== "object" || Array.isArray(doc)) return null;
  if (doc.client_id !== clientId) return null;

  const redirectUris = doc.redirect_uris;
  if (
    !Array.isArray(redirectUris) ||
    redirectUris.length === 0 ||
    !redirectUris.every((u) => typeof u === "string" && isRegistrableRedirectUri(u))
  ) {
    return null;
  }
  // Public-client check: mcpx only speaks token_endpoint_auth_method
  // "none" (+ PKCE). A document whose *preferred* method is something
  // else (ChatGPT declares private_key_jwt) is still acceptable when
  // it lists "none" in token_endpoint_auth_methods_supported — the
  // client is then treated as a public client and PKCE is mandatory
  // at /authorize as usual. A document that cannot do "none" at all
  // is rejected.
  const preferredMethod = doc.token_endpoint_auth_method;
  const supportedMethods = Array.isArray(doc.token_endpoint_auth_methods_supported)
    ? doc.token_endpoint_auth_methods_supported.filter((m): m is string => typeof m === "string")
    : undefined;
  const canDoNone =
    preferredMethod === undefined || preferredMethod === "none" || (supportedMethods?.includes("none") ?? false);
  if (!canDoNone) {
    return null;
  }
  if (supportedMethods !== undefined && supportedMethods.length > 0 && !supportedMethods.includes("none")) {
    return null;
  }

  const record: ClientRecord = {
    client_name: typeof doc.client_name === "string" ? doc.client_name : undefined,
    redirect_uris: redirectUris as string[],
    grant_types: Array.isArray(doc.grant_types)
      ? doc.grant_types.filter((g): g is string => typeof g === "string")
      : ["authorization_code"],
    response_types: Array.isArray(doc.response_types)
      ? doc.response_types.filter((g): g is string => typeof g === "string")
      : ["code"],
    token_endpoint_auth_method: "none",
    created_at: Math.floor(Date.now() / 1000),
  };
  await env.OAUTH_KV.put(cacheKey, JSON.stringify(record), { expirationTtl: CIMD_CACHE_TTL_S });
  return record;
}

async function getClient(env: OAuthEnv, clientId: string | null): Promise<ClientRecord | null> {
  return resolveClientRecord(env, clientId);
}

// ---------------------------------------------------------------------------
// Cloudflare Access JWT verification for /authorize.
//
// Access is the enforcement point (the /authorize app only lets the
// owner's identity through); this re-verification is defense in depth
// so the approval page never renders on a forged or stray request.

interface AccessClaims {
  email?: string;
  aud?: string | string[];
  exp?: number;
  iss?: string;
  [key: string]: unknown;
}

let jwksCache: { teamDomain: string; keys: JsonWebKey[]; fetchedAt: number } | null = null;

async function fetchJwks(teamDomain: string): Promise<JsonWebKey[] | null> {
  const now = Date.now();
  if (jwksCache && jwksCache.teamDomain === teamDomain && now - jwksCache.fetchedAt < 300_000) {
    return jwksCache.keys;
  }
  const res = await fetch(`https://${teamDomain}/cdn-cgi/access/certs`);
  if (!res.ok) return null;
  const body = (await res.json()) as { keys?: JsonWebKey[] };
  if (!Array.isArray(body.keys)) return null;
  jwksCache = { teamDomain, keys: body.keys, fetchedAt: now };
  return body.keys;
}

export async function verifyAccessAssertion(request: Request, env: OAuthEnv): Promise<AccessClaims | null> {
  const jwt = request.headers.get("Cf-Access-Jwt-Assertion");
  if (!jwt) return null;
  const parts = jwt.split(".");
  if (parts.length !== 3) return null;

  let header: { alg?: string; kid?: string };
  let claims: AccessClaims;
  try {
    header = JSON.parse(new TextDecoder().decode(base64urlDecode(parts[0]))) as typeof header;
    claims = JSON.parse(new TextDecoder().decode(base64urlDecode(parts[1]))) as AccessClaims;
  } catch {
    return null;
  }
  if (header.alg !== "RS256" || !header.kid) return null;

  const keys = await fetchJwks(env.ACCESS_TEAM_DOMAIN).catch(() => null);
  if (!keys) return null;
  const jwk = keys.find((k) => (k as { kid?: string }).kid === header.kid);
  if (!jwk) return null;

  let verified = false;
  try {
    const key = await crypto.subtle.importKey("jwk", jwk, { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" }, false, [
      "verify",
    ]);
    verified = await crypto.subtle.verify(
      "RSASSA-PKCS1-v1_5",
      key,
      base64urlDecode(parts[2]),
      encoder.encode(`${parts[0]}.${parts[1]}`),
    );
  } catch {
    return null;
  }
  if (!verified) return null;

  const now = Math.floor(Date.now() / 1000);
  if (typeof claims.exp !== "number" || claims.exp <= now) return null;
  const audiences = Array.isArray(claims.aud) ? claims.aud : [claims.aud];
  if (!audiences.includes(env.ACCESS_AUD)) return null;
  if (claims.iss !== `https://${env.ACCESS_TEAM_DOMAIN}`) return null;
  if (claims.email !== OWNER_EMAIL) return null;
  return claims;
}

// ---------------------------------------------------------------------------
// Agent identity & revocation helpers (F19, F21).

export const CONSENT_SECURITY_HEADERS: Record<string, string> = {
  "content-type": "text/html; charset=utf-8",
  "content-security-policy": "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'",
  "x-content-type-options": "nosniff",
  "cache-control": "no-store",
};

// The consent form POSTs to /authorize, which answers 302 to the
// client's redirect_uri. Browsers enforce form-action against that
// redirect chain, so 'self' alone silently blocks the return to
// external clients (ChatGPT: approve minted a code, the browser
// never navigated, the code sat unredeemed). Allow exactly the
// registered redirect origin for this request.
export function consentHeadersFor(redirectUri: string): Record<string, string> {
  // Only registered HTTPS and loopback HTTP destinations can extend
  // form-action. Keep the self-only policy for every other URI.
  if (!isRegistrableRedirectUri(redirectUri)) return CONSENT_SECURITY_HEADERS;
  const origin = new URL(redirectUri).origin;
  return {
    ...CONSENT_SECURITY_HEADERS,
    "content-security-policy": `default-src 'none'; style-src 'unsafe-inline'; form-action 'self' ${origin}`,
  };
}

export function authorizeErrorPage(status: number, message: string): Response {
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Developing MCP — authorization</title></head>
<body style="font-family: system-ui, sans-serif; max-width: 34rem; margin: 3rem auto; padding: 0 1rem;">
<h1>Developing MCP</h1>
<p>${escapeHtml(message)}</p>
</body></html>`;
  return new Response(html, { status, headers: CONSENT_SECURITY_HEADERS });
}

function redirectWithParams(redirectUri: string, params: Record<string, string>): Response {
  const url = new URL(redirectUri);
  for (const [key, value] of Object.entries(params)) url.searchParams.set(key, value);
  return new Response(null, {
    status: 302,
    headers: { location: url.toString(), "cache-control": "no-store" },
  });
}

export async function burnFamily(
  env: OAuthEnv,
  familyId: string,
  agentId: string | undefined,
  reason: string,
): Promise<void> {
  const now = Math.floor(Date.now() / 1000);
  if (familyId) {
    const marker: RevokedMarker = { revoked_at: now, agent_id: agentId, family_id: familyId, reason };
    await env.OAUTH_KV.put(`revoked_family:${familyId}`, JSON.stringify(marker), {
      expirationTtl: REVOCATION_TTL_S,
    });
  }
  if (agentId) {
    const agent = await env.OAUTH_KV.get<AgentRecord>(`agent:${agentId}`, "json");
    if (agent) {
      agent.status = "revoked";
      agent.revoked_at = now;
      await env.OAUTH_KV.put(`agent:${agentId}`, JSON.stringify(agent));
    }
  }
}

export async function isFamilyOrAgentRevoked(
  env: OAuthEnv,
  familyId: string | undefined,
  agentId: string | undefined,
): Promise<string | null> {
  if (!familyId) return "token missing family identity";
  const revokedFamily = await env.OAUTH_KV.get<RevokedMarker>(`revoked_family:${familyId}`, "json");
  if (revokedFamily) return "token family revoked";
  if (agentId) {
    const agent = await env.OAUTH_KV.get<AgentRecord>(`agent:${agentId}`, "json");
    if (agent && (agent.status === "revoked" || agent.revoked_at !== undefined)) {
      return "agent identity revoked";
    }
  }
  return null;
}

export function formatTtl(seconds: number): string {
  if (seconds % 3600 === 0) {
    const hours = seconds / 3600;
    return `${seconds} seconds (${hours} ${hours === 1 ? "hour" : "hours"})`;
  }
  if (seconds % 60 === 0) {
    const mins = seconds / 60;
    return `${seconds} seconds (${mins} ${mins === 1 ? "minute" : "minutes"})`;
  }
  return `${seconds} seconds`;
}

// ---------------------------------------------------------------------------
// Authorization endpoint (approval page + decision).

function renderConsentPage(
  pending: PendingRecord,
  nonce: string,
  clientLabel: string,
  level: ConsentLevel = "standard",
): Response {
  const redirectHost = new URL(pending.redirect_uri).host;
  const agentDisplay = pending.agent_id ?? "new agent identity (generated on approval)";
  const reposDisplay = pending.repos.length > 0 ? pending.repos.join(", ") : "none";
  const installationsDisplay = pending.installations.length > 0 ? pending.installations.join(", ") : "none";
  const capabilitiesDisplay =
    pending.capabilities.length > 0
      ? pending.capabilities.join(", ")
      : "none sent (standard client — choose tools below)";
  const hasWildcardWarning = pending.capabilities.includes("mcpx:bridge:*") || pending.capabilities.includes("fleet.*");
  const warningHtml = hasWildcardWarning
    ? `<p style="color: #9a3412; font-weight: 600;">Warning: this grant includes wildcard capabilities.</p>`
    : "";
  const hostRowsHtml = renderHostEnrollmentHtmlRows(pending);
  const consentHtml = renderConsentHtml(consentOffer(pending.scope, pending.capabilities), level);

  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Developing MCP — authorize</title></head>
<body style="font-family: system-ui, sans-serif; max-width: 38rem; margin: 3rem auto; padding: 0 1rem;">
<h1>Developing MCP</h1>
<p><strong>${escapeHtml(clientLabel)}</strong> is requesting OAuth authorization via
<code>${escapeHtml(redirectHost)}</code>.</p>
${warningHtml}
<dl style="background: #f8fafc; border: 1px solid #e2e8f0; border-radius: 6px; padding: 1rem;">
  <dt><strong>Seat</strong></dt><dd>${escapeHtml(pending.seat)}</dd>
  <dt><strong>Agent identity</strong></dt><dd><code>${escapeHtml(agentDisplay)}</code></dd>
  <dt><strong>Resource audience</strong></dt><dd><code>${escapeHtml(pending.resource)}</code></dd>
  <dt><strong>Requested scopes</strong></dt><dd><code>${escapeHtml(pending.scope)}</code></dd>
  <dt><strong>Requested capabilities</strong></dt><dd><code>${escapeHtml(capabilitiesDisplay)}</code></dd>
  <dt><strong>Repositories</strong></dt><dd><code>${escapeHtml(reposDisplay)}</code></dd>
  <dt><strong>Installations</strong></dt><dd><code>${escapeHtml(installationsDisplay)}</code></dd>${hostRowsHtml}
  <dt><strong>Access token TTL</strong></dt><dd>${escapeHtml(formatTtl(pending.token_ttl_s))}</dd>
  <dt><strong>Refresh token TTL</strong></dt><dd>${escapeHtml(formatTtl(REFRESH_TOKEN_TTL_S))}</dd>
</dl>
<p>Approving links this consent to the revocable Fleet agent identity above.
You can revoke access and refresh tokens immediately via <code>POST /revoke</code> or <code>POST /logout</code>.</p>
<form method="POST" action="/authorize">
<input type="hidden" name="nonce" value="${escapeHtml(nonce)}">
${consentHtml}
<button type="submit" name="decision" value="approve" style="padding: 0.5rem 1.25rem;">Approve</button>
<button type="submit" name="decision" value="deny" style="padding: 0.5rem 1.25rem;">Deny</button>
</form>
</body></html>`;
  return new Response(html, { status: 200, headers: consentHeadersFor(pending.redirect_uri) });
}

export async function authorizeGet(request: Request, env: OAuthEnv): Promise<Response> {
  const claims = await verifyAccessAssertion(request, env);
  if (!claims)
    return authorizeErrorPage(403, "This page is only reachable through the owner's Cloudflare Access sign-in.");

  const url = new URL(request.url);
  const params = url.searchParams;
  const clientId = params.get("client_id");
  const client = await getClient(env, clientId);
  if (!client || !clientId) return authorizeErrorPage(400, "Unknown client_id.");

  const redirectUri = params.get("redirect_uri");
  if (!redirectUri || !client.redirect_uris.includes(redirectUri)) {
    return authorizeErrorPage(400, "redirect_uri does not match a registered URI for this client.");
  }
  if (params.get("response_type") !== "code") {
    return authorizeErrorPage(400, "Only response_type=code is supported.");
  }
  const codeChallenge = params.get("code_challenge");
  if (!codeChallenge || params.get("code_challenge_method") !== "S256") {
    return authorizeErrorPage(400, "A PKCE code_challenge with method S256 is required.");
  }

  // RFC 8707 resource audience validation.
  const resourceResult = validateResource(params.get("resource"));
  if (!resourceResult.ok) {
    return authorizeErrorPage(400, `invalid_target: ${resourceResult.error}`);
  }

  // Bounded grant validation (backwards-compatible default: scope=mcpx, no wildcard caps).
  const scopeResult = validateScopes(params.get("scope"), true);
  if (!scopeResult.ok) {
    return authorizeErrorPage(400, `invalid_scope: ${scopeResult.error}`);
  }
  const seatResult = validateSeat(params.get("seat"), client.client_name ?? "oauth-client", false);
  if (!seatResult.ok) {
    return authorizeErrorPage(400, seatResult.error);
  }
  const agentIdResult = validateAgentId(params.get("agent_id"));
  if (!agentIdResult.ok) {
    return authorizeErrorPage(400, agentIdResult.error);
  }
  const reposResult = validateRepos(params.get("repos"));
  if (!reposResult.ok) {
    return authorizeErrorPage(400, reposResult.error);
  }
  const installationsResult = validateInstallations(params.get("installations"));
  if (!installationsResult.ok) {
    return authorizeErrorPage(400, installationsResult.error);
  }
  const capabilitiesResult = validateCapabilities(params.get("capabilities"));
  if (!capabilitiesResult.ok) {
    return authorizeErrorPage(400, capabilitiesResult.error);
  }
  // Exact-pair halves are offered as consent checkboxes below; the
  // pending record keeps the request as-sent and authorizePost applies
  // the owner's choice (complete the pair, or strip both halves).
  const ttlResult = validateTtlSeconds(params.get("ttl_seconds"), ACCESS_TOKEN_TTL_S, MAX_ACCESS_TOKEN_TTL_S);
  if (!ttlResult.ok) {
    return authorizeErrorPage(400, ttlResult.error);
  }
  const hostMetaResult = validateHostEnrollmentMetadata({
    enrollment_kind: params.get("enrollment_kind"),
    hostname: params.get("hostname"),
    allow_as_host: params.get("allow_as_host"),
    expected_capabilities: params.has("expected_capabilities")
      ? params.getAll("expected_capabilities").join(",")
      : undefined,
    disallow_extra_capabilities: params.get("disallow_extra_capabilities"),
    auto_pools: params.has("auto_pools") ? params.getAll("auto_pools").join(",") : undefined,
  });
  if (!hostMetaResult.ok) {
    return authorizeErrorPage(400, hostMetaResult.error);
  }

  const nonce = randomToken(24);
  const pending: PendingRecord = {
    client_id: clientId,
    redirect_uri: redirectUri,
    state: params.get("state") ?? undefined,
    scope: scopeResult.scope,
    resource: resourceResult.resource,
    code_challenge: codeChallenge,
    seat: seatResult.seat,
    agent_id: agentIdResult.agent_id,
    repos: reposResult.repos,
    installations: installationsResult.installations,
    capabilities: capabilitiesResult.capabilities,
    token_ttl_s: ttlResult.ttl,
    ...pickHostEnrollmentMetadata(hostMetaResult.metadata),
  };
  await env.OAUTH_KV.put(`pending:${nonce}`, JSON.stringify(pending), { expirationTtl: PENDING_TTL_S });

  const clientLabel = client.client_name ? `${client.client_name} (${clientId})` : clientId;
  return renderConsentPage(pending, nonce, clientLabel);
}

export async function authorizePost(request: Request, env: OAuthEnv): Promise<Response> {
  const claims = await verifyAccessAssertion(request, env);
  if (!claims)
    return authorizeErrorPage(403, "This page is only reachable through the owner's Cloudflare Access sign-in.");

  const form = await request.formData();
  const nonce = form.get("nonce");
  const decision = form.get("decision");
  if (typeof nonce !== "string" || !nonce) return authorizeErrorPage(400, "Missing authorization request nonce.");

  const pending = await env.OAUTH_KV.get<PendingRecord>(`pending:${nonce}`, "json");
  // The pending request is single-use regardless of the outcome.
  await env.OAUTH_KV.delete(`pending:${nonce}`);
  if (!pending) {
    // Re-approve after a lost redirect (browser blocked the return,
    // double tap, back button): the first approve already recorded
    // the grant. Mint a fresh code and redirect again instead of
    // stranding the owner on an "expired" page.
    const approved = await env.OAUTH_KV.get<ApprovedRecord>(`approved:${nonce}`, "json");
    if (approved && decision === "approve") {
      return mintCodeAndRedirect(request, env, approved.pending, approved.agent_id, approved.family_id);
    }
    return authorizeErrorPage(
      400,
      "This authorization request has expired or was already used. " +
        "Go back to the app you were connecting and start the connection again.",
    );
  }

  // Apply-level is a re-render, not a decision: re-issue the pending
  // request under a fresh nonce with the chosen level pre-ticked.
  // No inline script on the consent page (CSP stays default-src none).
  if (decision === "apply_level") {
    const levelRaw = form.get("consent_level");
    const level: ConsentLevel = levelRaw === "readonly" || levelRaw === "full" ? levelRaw : "standard";
    const freshNonce = randomToken(24);
    await env.OAUTH_KV.put(`pending:${freshNonce}`, JSON.stringify(pending), {
      expirationTtl: PENDING_TTL_S,
    });
    const client = await getClient(env, pending.client_id);
    const clientLabel = client?.client_name ? `${client.client_name} (${pending.client_id})` : pending.client_id;
    return renderConsentPage(pending, freshNonce, clientLabel, level);
  }

  const stateParam: Record<string, string> = pending.state ? { state: pending.state } : {};
  // RFC 9207: every authorization response redirect carries `iss` so
  // clients sharing a redirect URI across servers can tell who sent it.
  if (decision !== "approve") {
    return redirectWithParams(pending.redirect_uri, {
      error: "access_denied",
      iss: issuerForHost(hostnameOf(request.url)),
      ...stateParam,
    });
  }

  // Consent v2 (#36387): the ticked tools are exactly the grant.
  // Capabilities = ticked tools (+ ticked wildcard rows); scopes =
  // exactly the scopes those tools require. Exact pairs are ordinary
  // rows in the list, so ticking one grants both halves together.
  if (form.get("consent_v") === "2") {
    const offer = consentOffer(pending.scope, pending.capabilities);
    // Choosing a level different from the one the page was rendered
    // with and pressing Approve applies that level. Without this,
    // picking Full then Approve silently submitted the Standard
    // pre-ticks (atlas admin tools left unchecked) because the
    // re-tick only happened on the separate Apply-level submit.
    const chosenLevelRaw = form.get("consent_level");
    const chosenLevel: ConsentLevel | null =
      chosenLevelRaw === "readonly" || chosenLevelRaw === "standard" || chosenLevelRaw === "full"
        ? chosenLevelRaw
        : null;
    const appliedLevel = form.get("consent_applied_level");
    const tools =
      chosenLevel !== null && chosenLevel !== appliedLevel
        ? [...defaultSelection(offer, chosenLevel)]
        : form.getAll("consent_tool").filter((v): v is string => typeof v === "string");
    const grant = grantFromSelection(offer, {
      tools,
      extraCapabilities: form.getAll("consent_cap").filter((v): v is string => typeof v === "string"),
      orphanScopes: form.getAll("consent_scope").filter((v): v is string => typeof v === "string"),
    });
    pending.scope = grant.scope;
    pending.capabilities = grant.capabilities;
  } else {
    // Legacy posts (no consent fields): apply the owner's exact-pair
    // choices — ticked completes the pair, unticked strips both halves
    // so no owner grant is minted.
    let finalGrant = { scope: pending.scope, capabilities: pending.capabilities };
    for (const pair of EXACT_GRANT_PAIRS) {
      if (!exactPairRequested(finalGrant.scope, finalGrant.capabilities, pair)) continue;
      const choices = form.getAll(pair.field);
      const pairComplete =
        finalGrant.scope.split(/\s+/).includes(pair.scope) && finalGrant.capabilities.includes(pair.tool);
      // Browser posts carry hidden "no" + optional checkbox "yes". A post
      // with no choice field at all (legacy client) keeps an already
      // complete pair — approval itself is the explicit act — and strips
      // a partial pair, failing closed.
      const include = choices.includes("yes") || (choices.length === 0 && pairComplete);
      finalGrant = include
        ? completeExactGrantPairs(finalGrant.scope, finalGrant.capabilities)
        : stripExactGrantPair(finalGrant.scope, finalGrant.capabilities, pair);
    }
    pending.scope = finalGrant.scope;
    pending.capabilities = finalGrant.capabilities;
  }

  const now = Math.floor(Date.now() / 1000);
  const familyId = `fam_${randomHex(16)}`;
  const agentId = pending.agent_id ?? `agt_${randomHex(12)}`;

  const hostMeta = pickHostEnrollmentMetadata(pending);
  const agentRecord: AgentRecord = {
    agent_id: agentId,
    status: "active",
    client_id: pending.client_id,
    seat: pending.seat,
    repos: pending.repos,
    installations: pending.installations,
    capabilities: pending.capabilities,
    scope: pending.scope,
    resource: pending.resource,
    family_id: familyId,
    created_at: now,
    ...hostMeta,
  };
  await env.OAUTH_KV.put(`agent:${agentId}`, JSON.stringify(agentRecord));

  // Remember the approved grant briefly so a re-approve (lost
  // redirect, double tap) can re-issue instead of erroring.
  const approved: ApprovedRecord = { pending, agent_id: agentId, family_id: familyId };
  await env.OAUTH_KV.put(`approved:${nonce}`, JSON.stringify(approved), { expirationTtl: CODE_TTL_S });
  return mintCodeAndRedirect(request, env, pending, agentId, familyId);
}

interface ApprovedRecord {
  pending: PendingRecord;
  agent_id: string;
  family_id: string;
}

async function mintCodeAndRedirect(
  request: Request,
  env: OAuthEnv,
  pending: PendingRecord,
  agentId: string,
  familyId: string,
): Promise<Response> {
  const now = Math.floor(Date.now() / 1000);
  const hostMeta = pickHostEnrollmentMetadata(pending);
  const code = randomToken(32);
  const record: CodeRecord = {
    ...(hasLaunchpadGrantPair(pending.scope, pending.capabilities) ? { launchpad_owner_grant: true as const } : {}),
    ...(hasIdGrantPair(pending.scope, pending.capabilities) ? { id_owner_grant: true as const } : {}),
    client_id: pending.client_id,
    redirect_uri: pending.redirect_uri,
    code_challenge: pending.code_challenge,
    scope: pending.scope,
    resource: pending.resource,
    seat: pending.seat,
    agent_id: agentId,
    repos: pending.repos,
    installations: pending.installations,
    capabilities: pending.capabilities,
    family_id: familyId,
    token_ttl_s: pending.token_ttl_s,
    exp: now + CODE_TTL_S,
    ...hostMeta,
  };
  await env.OAUTH_KV.put(`code:${await sha256Hex(code)}`, JSON.stringify(record), { expirationTtl: CODE_TTL_S });
  const stateParam: Record<string, string> = pending.state ? { state: pending.state } : {};
  return redirectWithParams(pending.redirect_uri, {
    code,
    iss: issuerForHost(hostnameOf(request.url)),
    ...stateParam,
  });
}

// ---------------------------------------------------------------------------
// Token endpoint (F18, F19, F21).

export interface TokenGrant extends HostEnrollmentMetadata {
  /** Set only by an Access-verified, explicitly approved catalog grant. */
  launchpad_owner_grant?: true;
  /** Set only by an Access-verified, explicitly approved id.nav grant. */
  id_owner_grant?: true;
  enrollment_method?: EnrollmentMethod;
  client_id: string;
  agent_id: string;
  seat: string;
  resource: string;
  scope: string;
  repos: string[];
  installations: string[];
  capabilities: string[];
  family_id: string;
  token_ttl_s: number;
}

export interface MintedTokenFamily {
  agent_id: string;
  family_id: string;
  token_ttl_s: number;
  access_token: string;
  refresh_token: string;
  record: TokenRecord;
  payload: Record<string, unknown>;
}

export async function writeEnrollmentAudit(env: OAuthEnv, record: EnrollmentAuditRecord): Promise<void> {
  await env.OAUTH_KV.put(`enroll_audit:${record.agent_id}`, JSON.stringify(record));
}

export async function mintTokenFamily(
  env: OAuthEnv,
  input: HostEnrollmentMetadata & {
    client_id: string;
    seat: string;
    resource: string;
    scope: string;
    repos: string[];
    installations: string[];
    capabilities: string[];
    token_ttl_s: number;
    agent_id?: string;
    enrollment_method: EnrollmentMethod;
    launchpad_owner_grant?: true;
    id_owner_grant?: true;
  },
): Promise<MintedTokenFamily> {
  const now = Math.floor(Date.now() / 1000);
  const ttl = Math.min(Math.max(input.token_ttl_s || ACCESS_TOKEN_TTL_S, 1), MAX_ACCESS_TOKEN_TTL_S);
  const familyId = `fam_${randomHex(16)}`;
  const agentId = input.agent_id ?? `agt_${randomHex(12)}`;
  const hostMeta = pickHostEnrollmentMetadata(input);

  const agentRecord: AgentRecord = {
    agent_id: agentId,
    status: "active",
    enrollment_method: input.enrollment_method,
    client_id: input.client_id,
    seat: input.seat,
    repos: input.repos,
    installations: input.installations,
    capabilities: input.capabilities,
    scope: input.scope,
    resource: input.resource,
    family_id: familyId,
    created_at: now,
    ...hostMeta,
  };
  await env.OAUTH_KV.put(`agent:${agentId}`, JSON.stringify(agentRecord));

  const accessToken = randomToken(32);
  const refreshToken = randomToken(32);
  const baseFields = {
    ...(input.launchpad_owner_grant === true && hasLaunchpadGrantPair(input.scope, input.capabilities)
      ? { launchpad_owner_grant: true as const }
      : {}),
    ...(input.id_owner_grant === true && hasIdGrantPair(input.scope, input.capabilities)
      ? { id_owner_grant: true as const }
      : {}),
    enrollment_method: input.enrollment_method,
    client_id: input.client_id,
    agent_id: agentId,
    seat: input.seat,
    resource: input.resource,
    scope: input.scope,
    repos: input.repos,
    installations: input.installations,
    capabilities: input.capabilities,
    family_id: familyId,
    token_ttl_s: ttl,
    issued_at: now,
    ...hostMeta,
  };
  const accessRecord: TokenRecord = { ...baseFields, expires_at: now + ttl, exp: now + ttl };
  const refreshRecord: TokenRecord = {
    ...baseFields,
    expires_at: now + REFRESH_TOKEN_TTL_S,
    exp: now + REFRESH_TOKEN_TTL_S,
  };
  await env.OAUTH_KV.put(`at:${await sha256Hex(accessToken)}`, JSON.stringify(accessRecord), {
    expirationTtl: ttl,
  });
  await env.OAUTH_KV.put(`rt:${await sha256Hex(refreshToken)}`, JSON.stringify(refreshRecord), {
    expirationTtl: REFRESH_TOKEN_TTL_S,
  });
  return {
    agent_id: agentId,
    family_id: familyId,
    token_ttl_s: ttl,
    access_token: accessToken,
    refresh_token: refreshToken,
    record: accessRecord,
    payload: {
      access_token: accessToken,
      token_type: "Bearer",
      expires_in: ttl,
      refresh_token: refreshToken,
      scope: input.scope,
      resource: input.resource,
      agent_id: agentId,
      seat: input.seat,
      repos: input.repos,
      installations: input.installations,
      capabilities: input.capabilities,
      ...hostMeta,
    },
  };
}

async function issueTokens(env: OAuthEnv, grant: TokenGrant, status = 200): Promise<Response> {
  const now = Math.floor(Date.now() / 1000);
  const ttl = Math.min(Math.max(grant.token_ttl_s || ACCESS_TOKEN_TTL_S, 1), MAX_ACCESS_TOKEN_TTL_S);
  const accessToken = randomToken(32);
  const refreshToken = randomToken(32);
  const hostMeta = pickHostEnrollmentMetadata(grant);
  const baseFields = {
    ...(grant.launchpad_owner_grant === true && hasLaunchpadGrantPair(grant.scope, grant.capabilities)
      ? { launchpad_owner_grant: true as const }
      : {}),
    ...(grant.id_owner_grant === true && hasIdGrantPair(grant.scope, grant.capabilities)
      ? { id_owner_grant: true as const }
      : {}),
    ...(grant.enrollment_method ? { enrollment_method: grant.enrollment_method } : {}),
    client_id: grant.client_id,
    agent_id: grant.agent_id,
    seat: grant.seat,
    resource: grant.resource,
    scope: grant.scope,
    repos: grant.repos,
    installations: grant.installations,
    capabilities: grant.capabilities,
    family_id: grant.family_id,
    token_ttl_s: ttl,
    issued_at: now,
    ...hostMeta,
  };
  const accessRecord: TokenRecord = { ...baseFields, expires_at: now + ttl, exp: now + ttl };
  const refreshRecord: TokenRecord = {
    ...baseFields,
    expires_at: now + REFRESH_TOKEN_TTL_S,
    exp: now + REFRESH_TOKEN_TTL_S,
  };
  await env.OAUTH_KV.put(`at:${await sha256Hex(accessToken)}`, JSON.stringify(accessRecord), {
    expirationTtl: ttl,
  });
  await env.OAUTH_KV.put(`rt:${await sha256Hex(refreshToken)}`, JSON.stringify(refreshRecord), {
    expirationTtl: REFRESH_TOKEN_TTL_S,
  });
  return json(
    {
      access_token: accessToken,
      token_type: "Bearer",
      expires_in: ttl,
      refresh_token: refreshToken,
      scope: grant.scope,
      resource: grant.resource,
      agent_id: grant.agent_id,
      seat: grant.seat,
      repos: grant.repos,
      installations: grant.installations,
      capabilities: grant.capabilities,
      ...hostMeta,
    },
    status,
    { "cache-control": "no-store" },
  );
}

export async function tokenEndpoint(request: Request, env: OAuthEnv): Promise<Response> {
  let form: FormData | null;
  try {
    form = env.PM_MANAGED_AUTHORITY ? await readManagedEnabledTokenForm(request) : await request.formData();
  } catch {
    form = null;
  }
  if (form === null) return oauthError("invalid_request", "request body must be application/x-www-form-urlencoded");
  const grantType = form.get("grant_type");
  if (grantType === "client_credentials") return exchangeManagedClient(request, form, env.PM_MANAGED_AUTHORITY);
  if (grantType === DEVICE_GRANT_TYPE) return deviceTokenExchange(form, env);

  if (grantType === "authorization_code") {
    const code = form.get("code");
    const clientId = form.get("client_id");
    const redirectUri = form.get("redirect_uri");
    const verifier = form.get("code_verifier");
    const resourceParam = form.get("resource");
    if (
      typeof code !== "string" ||
      typeof clientId !== "string" ||
      typeof redirectUri !== "string" ||
      typeof verifier !== "string"
    ) {
      return oauthError("invalid_request", "code, client_id, redirect_uri and code_verifier are required");
    }
    if (resourceParam !== null && typeof resourceParam !== "string") {
      return oauthError("invalid_target", "resource must be a string");
    }
    const resourceCheck = validateResource(resourceParam);
    if (!resourceCheck.ok) {
      return oauthError("invalid_target", resourceCheck.error);
    }

    const codeHash = await sha256Hex(code);
    const codeKey = `code:${codeHash}`;
    const usedKey = `used_code:${codeHash}`;

    // Replay detection: reusing an already-consumed code burns the entire family.
    const usedMarker = await env.OAUTH_KV.get<UsedMarker>(usedKey, "json");
    if (usedMarker) {
      await burnFamily(env, usedMarker.family_id, usedMarker.agent_id, "authorization_code_replay");
      return oauthError("invalid_grant", "authorization code was already used");
    }

    const record = await env.OAUTH_KV.get<CodeRecord>(codeKey, "json");
    if (!record) return oauthError("invalid_grant", "unknown or expired authorization code");

    const now = Math.floor(Date.now() / 1000);
    // Record consumption and delete the code before any check so it cannot
    // be retried, and so any future replay detects and burns the family.
    await env.OAUTH_KV.put(
      usedKey,
      JSON.stringify({
        family_id: record.family_id,
        agent_id: record.agent_id,
        client_id: record.client_id,
        used_at: now,
      } satisfies UsedMarker),
      { expirationTtl: REVOCATION_TTL_S },
    );
    await env.OAUTH_KV.delete(codeKey);

    if (record.exp <= now) return oauthError("invalid_grant", "authorization code expired");
    if (record.client_id !== clientId)
      return oauthError("invalid_grant", "client_id does not match the authorization request");
    if (record.redirect_uri !== redirectUri)
      return oauthError("invalid_grant", "redirect_uri does not match the authorization request");
    // RFC 8707 resource is optional at the token endpoint; when the
    // client omits it, the grant's own audience stands (it was
    // validated against the allowlist at /authorize).
    if (resourceParam !== null && resourceCheck.resource !== record.resource)
      return oauthError("invalid_target", "resource does not match the authorization request");
    if ((await sha256Base64url(verifier)) !== record.code_challenge) {
      return oauthError("invalid_grant", "PKCE code_verifier does not match the challenge");
    }
    const revokedReason = await isFamilyOrAgentRevoked(env, record.family_id, record.agent_id);
    if (revokedReason) return oauthError("invalid_grant", revokedReason);

    return issueTokens(env, {
      client_id: record.client_id,
      agent_id: record.agent_id,
      seat: record.seat,
      resource: record.resource,
      scope: record.scope,
      repos: record.repos,
      installations: record.installations,
      capabilities: record.capabilities,
      family_id: record.family_id,
      token_ttl_s: record.token_ttl_s,
      launchpad_owner_grant: record.launchpad_owner_grant,
      id_owner_grant: record.id_owner_grant,
      ...pickHostEnrollmentMetadata(record),
    });
  }

  if (grantType === "refresh_token") {
    const refreshToken = form.get("refresh_token");
    const clientId = form.get("client_id");
    const resourceParam = form.get("resource");
    const scopeParam = form.get("scope");
    if (typeof refreshToken !== "string" || typeof clientId !== "string") {
      return oauthError("invalid_request", "refresh_token and client_id are required");
    }
    if (resourceParam !== null && typeof resourceParam !== "string") {
      return oauthError("invalid_target", "resource must be a string");
    }
    const resourceCheck = validateResource(resourceParam);
    if (!resourceCheck.ok) {
      return oauthError("invalid_target", resourceCheck.error);
    }

    const refreshHash = await sha256Hex(refreshToken);
    const refreshKey = `rt:${refreshHash}`;
    const usedKey = `used_rt:${refreshHash}`;

    // Replay detection: reusing an already-rotated refresh token burns the entire family.
    const usedMarker = await env.OAUTH_KV.get<UsedMarker>(usedKey, "json");
    if (usedMarker) {
      await burnFamily(env, usedMarker.family_id, usedMarker.agent_id, "refresh_token_replay");
      return oauthError("invalid_grant", "refresh token was already used");
    }

    const revokedRt = await env.OAUTH_KV.get<RevokedMarker>(`revoked_rt:${refreshHash}`, "json");
    if (revokedRt) return oauthError("invalid_grant", "refresh token revoked");

    const record = await env.OAUTH_KV.get<TokenRecord>(refreshKey, "json");
    if (!record) return oauthError("invalid_grant", "unknown or expired refresh token");

    const now = Math.floor(Date.now() / 1000);
    // Rotation: mark used and delete before checking so replays burn the family.
    await env.OAUTH_KV.put(
      usedKey,
      JSON.stringify({
        family_id: record.family_id,
        agent_id: record.agent_id,
        client_id: record.client_id,
        used_at: now,
      } satisfies UsedMarker),
      { expirationTtl: REVOCATION_TTL_S },
    );
    await env.OAUTH_KV.delete(refreshKey);

    if (record.revoked_at !== undefined) return oauthError("invalid_grant", "refresh token revoked");
    const revokedReason = await isFamilyOrAgentRevoked(env, record.family_id, record.agent_id);
    if (revokedReason) return oauthError("invalid_grant", revokedReason);

    const expiresAt = typeof record.expires_at === "number" ? record.expires_at : (record.exp ?? 0);
    if (expiresAt <= now) return oauthError("invalid_grant", "refresh token expired");
    if (record.client_id !== clientId) return oauthError("invalid_grant", "client_id does not match the refresh token");
    if (resourceParam !== null && resourceCheck.resource !== record.resource) {
      return oauthError("invalid_target", "resource does not match the refresh token");
    }
    if (!isAllowedResource(record.resource)) {
      return oauthError("invalid_target", "refresh token audience is invalid");
    }

    let nextScope = record.scope;
    if (scopeParam !== null) {
      if (typeof scopeParam !== "string") return oauthError("invalid_scope", "scope must be a string");
      const reqScopes = validateScopes(scopeParam, false);
      if (!reqScopes.ok) return oauthError("invalid_scope", reqScopes.error);
      const grantedSet = new Set(record.scope.split(/\s+/).filter(Boolean));
      if (!reqScopes.scopes.every((s) => grantedSet.has(s))) {
        return oauthError("invalid_scope", "requested scope exceeds original grant");
      }
      nextScope = reqScopes.scope;
    }

    return issueTokens(env, {
      client_id: record.client_id,
      agent_id: record.agent_id,
      seat: record.seat,
      resource: record.resource,
      scope: nextScope,
      launchpad_owner_grant: record.launchpad_owner_grant,
      id_owner_grant: record.id_owner_grant,
      repos: record.repos ?? [],
      installations: record.installations ?? [],
      capabilities: record.capabilities ?? [],
      family_id: record.family_id,
      token_ttl_s: record.token_ttl_s ?? ACCESS_TOKEN_TTL_S,
      enrollment_method: record.enrollment_method,
      ...pickHostEnrollmentMetadata(record),
    });
  }

  return oauthError(
    "unsupported_grant_type",
    `grant_type must be authorization_code, refresh_token, or ${DEVICE_GRANT_TYPE}`,
  );
}

// ---------------------------------------------------------------------------
// RFC 7009 revocation & logout endpoints (F21).

export async function revokeEndpoint(request: Request, env: OAuthEnv): Promise<Response> {
  const url = new URL(request.url);
  if (url.searchParams.has("token")) {
    return oauthError("invalid_request", "token must not be passed in URL query parameters");
  }

  let token: unknown;
  let tokenTypeHint: unknown;
  const contentType = (request.headers.get("content-type") ?? "").toLowerCase();
  if (contentType.includes("application/json")) {
    let body: Record<string, unknown>;
    try {
      body = (await request.json()) as Record<string, unknown>;
    } catch {
      return oauthError("invalid_request", "request body must be valid JSON or form-urlencoded");
    }
    if (!body || typeof body !== "object" || Array.isArray(body)) {
      return oauthError("invalid_request", "request body must be a JSON object");
    }
    token = body.token;
    tokenTypeHint = body.token_type_hint;
  } else {
    let form: FormData;
    try {
      form = await request.formData();
    } catch {
      return oauthError(
        "invalid_request",
        "request body must be application/x-www-form-urlencoded or application/json",
      );
    }
    token = form.get("token");
    tokenTypeHint = form.get("token_type_hint");
  }

  if (typeof token !== "string" || !token.trim()) {
    return oauthError("invalid_request", "token is required");
  }

  const hash = await sha256Hex(token.trim());
  const now = Math.floor(Date.now() / 1000);
  const searchOrder: Array<"at" | "rt"> = tokenTypeHint === "refresh_token" ? ["rt", "at"] : ["at", "rt"];

  let revokedActive = false;
  for (const kind of searchOrder) {
    const key = `${kind}:${hash}`;
    const record = await env.OAUTH_KV.get<TokenRecord>(key, "json");
    if (record) {
      const marker: RevokedMarker = {
        revoked_at: now,
        agent_id: record.agent_id,
        family_id: record.family_id,
        reason: "rfc7009_revoke",
      };
      await env.OAUTH_KV.put(`revoked_${kind}:${hash}`, JSON.stringify(marker), {
        expirationTtl: REVOCATION_TTL_S,
      });
      await env.OAUTH_KV.delete(key);
      await burnFamily(env, record.family_id, record.agent_id, "rfc7009_revoke");
      revokedActive = true;
      break;
    }
  }
  if (!revokedActive) {
    const usedRt = await env.OAUTH_KV.get<UsedMarker>(`used_rt:${hash}`, "json");
    if (usedRt) {
      await burnFamily(env, usedRt.family_id, usedRt.agent_id, "rfc7009_revoke_rotated_rt");
    }
  }

  // RFC 7009 §2.2: always respond 200 even for unknown or already-revoked tokens.
  return json({ ok: true }, 200, { "cache-control": "no-store" });
}

export async function logoutEndpoint(request: Request, env: OAuthEnv & { MACHINE_BEARER?: string }): Promise<Response> {
  // Path 1: Owner Cloudflare Access JWT may revoke a specific agent_id.
  const claims = await verifyAccessAssertion(request, env);
  if (claims) {
    let body: Record<string, unknown> = {};
    const raw = await request.text();
    if (raw.trim()) {
      try {
        body = JSON.parse(raw) as Record<string, unknown>;
      } catch {
        return oauthError("invalid_request", "request body must be a JSON object");
      }
    }
    const agentIdResult = validateAgentId(body.agent_id);
    if (!agentIdResult.ok || !agentIdResult.agent_id) {
      return oauthError("invalid_request", "valid agent_id is required for Access-authenticated logout");
    }
    const agent = await env.OAUTH_KV.get<AgentRecord>(`agent:${agentIdResult.agent_id}`, "json");
    if (agent) {
      await burnFamily(env, agent.family_id, agent.agent_id, "logout_owner");
    }
    return json({ ok: true, revoked: Boolean(agent), agent_id: agentIdResult.agent_id }, 200, {
      "cache-control": "no-store",
    });
  }

  // Path 2: Caller Bearer access token revokes its own family and agent identity.
  const auth = await authenticateAccessToken(request, env);
  if (!auth.ok) {
    return oauthError(auth.error, auth.reason, auth.status);
  }
  if (auth.source === "machine_bearer") {
    return oauthError("invalid_request", "static machine bearer cannot be revoked via /logout");
  }
  const now = Math.floor(Date.now() / 1000);
  await env.OAUTH_KV.put(
    `revoked_at:${auth.tokenHash}`,
    JSON.stringify({
      revoked_at: now,
      agent_id: auth.token.agent_id,
      family_id: auth.token.family_id,
      reason: "logout_bearer",
    } satisfies RevokedMarker),
    { expirationTtl: REVOCATION_TTL_S },
  );
  await env.OAUTH_KV.delete(`at:${auth.tokenHash}`);
  await burnFamily(env, auth.token.family_id, auth.token.agent_id, "logout_bearer");
  return json({ ok: true, revoked: true, agent_id: auth.token.agent_id }, 200, {
    "cache-control": "no-store",
  });
}

// ---------------------------------------------------------------------------
// Noninteractive CLI bootstrap mint & exchange (F22).

export interface BootstrapMintInput {
  seat: string;
  scope?: string;
  repos?: string[];
  installations?: string[];
  capabilities?: string[];
  resource?: string;
  client_id?: string;
  agent_id?: string;
  ttl_seconds?: number;
  token_ttl_seconds?: number;
}

export type BootstrapMintResult =
  | {
      ok: true;
      status: 201;
      body: {
        bootstrap_token: string;
        expires_at: number;
        expires_in: number;
        agent_id: string;
        seat: string;
        repos: string[];
        installations: string[];
        capabilities: string[];
        scope: string;
        resource: string;
      };
    }
  | {
      ok: false;
      status: 400 | 500;
      error: string;
      error_description: string;
    };

export async function mintBootstrapFromInput(
  input: BootstrapMintInput | Record<string, unknown>,
  env: OAuthEnv,
): Promise<BootstrapMintResult> {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    return {
      ok: false,
      status: 400,
      error: "invalid_request",
      error_description: "request body must be a JSON object",
    };
  }
  const body = input as Record<string, unknown>;

  const seatResult = validateSeat(body.seat, "", true);
  if (!seatResult.ok) {
    return { ok: false, status: 400, error: "invalid_request", error_description: seatResult.error };
  }

  const resourceResult = validateResource(typeof body.resource === "string" ? body.resource : undefined);
  if (!resourceResult.ok) {
    return { ok: false, status: 400, error: "invalid_target", error_description: resourceResult.error };
  }

  const scopeResult = validateScopes(typeof body.scope === "string" ? body.scope : undefined, true);
  if (!scopeResult.ok) {
    return { ok: false, status: 400, error: "invalid_scope", error_description: scopeResult.error };
  }

  const reposResult = validateRepos(body.repos);
  if (!reposResult.ok) {
    return { ok: false, status: 400, error: "invalid_request", error_description: reposResult.error };
  }

  const installationsResult = validateInstallations(body.installations);
  if (!installationsResult.ok) {
    return { ok: false, status: 400, error: "invalid_request", error_description: installationsResult.error };
  }

  const capabilitiesResult = validateCapabilities(body.capabilities);
  if (!capabilitiesResult.ok) {
    return { ok: false, status: 400, error: "invalid_request", error_description: capabilitiesResult.error };
  }

  const agentIdResult = validateAgentId(body.agent_id);
  if (!agentIdResult.ok) {
    return { ok: false, status: 400, error: "invalid_request", error_description: agentIdResult.error };
  }

  if (hasMismatchedLaunchpadGrant(scopeResult.scope, capabilitiesResult.capabilities)) {
    return {
      ok: false,
      status: 400,
      error: "invalid_scope",
      error_description: "Launchpad requires both its exact catalog scope and tool capability.",
    };
  }

  if (hasMismatchedIdGrant(scopeResult.scope, capabilitiesResult.capabilities)) {
    return {
      ok: false,
      status: 400,
      error: "invalid_scope",
      error_description: "id.nav requires both its exact nav scope and tool capability.",
    };
  }

  const bootTtlResult = validateTtlSeconds(body.ttl_seconds, BOOTSTRAP_DEFAULT_TTL_S, BOOTSTRAP_MAX_TTL_S);
  if (!bootTtlResult.ok) {
    return { ok: false, status: 400, error: "invalid_request", error_description: bootTtlResult.error };
  }

  const tokenTtlResult = validateTtlSeconds(body.token_ttl_seconds, ACCESS_TOKEN_TTL_S, MAX_ACCESS_TOKEN_TTL_S);
  if (!tokenTtlResult.ok) {
    return { ok: false, status: 400, error: "invalid_request", error_description: tokenTtlResult.error };
  }

  const clientId =
    typeof body.client_id === "string" && body.client_id.trim().length > 0 && body.client_id.trim().length <= 128
      ? body.client_id.trim()
      : "bootstrap-cli";

  const now = Math.floor(Date.now() / 1000);
  const agentId = agentIdResult.agent_id ?? `agt_${randomHex(12)}`;
  const familyId = `fam_${randomHex(16)}`;
  const bootstrapToken = `mcpx_boot_${randomHex(32)}`;
  const bootHash = await sha256Hex(bootstrapToken);
  const expiresAt = now + bootTtlResult.ttl;

  const agentRecord: AgentRecord = {
    agent_id: agentId,
    status: "active",
    client_id: clientId,
    seat: seatResult.seat,
    repos: reposResult.repos,
    installations: installationsResult.installations,
    capabilities: capabilitiesResult.capabilities,
    scope: scopeResult.scope,
    resource: resourceResult.resource,
    family_id: familyId,
    created_at: now,
  };
  await env.OAUTH_KV.put(`agent:${agentId}`, JSON.stringify(agentRecord));

  const record: BootstrapRecord = {
    ...(hasLaunchpadGrantPair(scopeResult.scope, capabilitiesResult.capabilities)
      ? { launchpad_owner_grant: true as const }
      : {}),
    ...(hasIdGrantPair(scopeResult.scope, capabilitiesResult.capabilities) ? { id_owner_grant: true as const } : {}),
    client_id: clientId,
    agent_id: agentId,
    seat: seatResult.seat,
    repos: reposResult.repos,
    installations: installationsResult.installations,
    capabilities: capabilitiesResult.capabilities,
    scope: scopeResult.scope,
    resource: resourceResult.resource,
    family_id: familyId,
    token_ttl_s: tokenTtlResult.ttl,
    issued_at: now,
    expires_at: expiresAt,
    used: false,
  };
  await env.OAUTH_KV.put(`boot:${bootHash}`, JSON.stringify(record), { expirationTtl: bootTtlResult.ttl });

  return {
    ok: true,
    status: 201,
    body: {
      bootstrap_token: bootstrapToken,
      expires_at: expiresAt,
      expires_in: bootTtlResult.ttl,
      agent_id: agentId,
      seat: seatResult.seat,
      repos: reposResult.repos,
      installations: installationsResult.installations,
      capabilities: capabilitiesResult.capabilities,
      scope: scopeResult.scope,
      resource: resourceResult.resource,
    },
  };
}

export async function bootstrapMintEndpoint(request: Request, env: OAuthEnv): Promise<Response> {
  const claims = await verifyAccessAssertion(request, env);
  if (!claims) {
    return oauthError("access_denied", "owner Cloudflare Access assertion required", 403);
  }

  let body: Record<string, unknown>;
  try {
    body = (await request.json()) as Record<string, unknown>;
  } catch {
    return oauthError("invalid_request", "request body must be a JSON object");
  }

  const result = await mintBootstrapFromInput(body, env);
  if (!result.ok) {
    return oauthError(result.error, result.error_description, result.status);
  }
  return json(result.body, result.status, { "cache-control": "no-store" });
}

export async function bootstrapExchangeEndpoint(request: Request, env: OAuthEnv): Promise<Response> {
  const url = new URL(request.url);
  if (url.search && url.search.length > 0) {
    return oauthError("invalid_request", "bootstrap credentials must not be passed in URL query parameters");
  }

  let body: Record<string, unknown>;
  try {
    body = (await request.json()) as Record<string, unknown>;
  } catch {
    return oauthError("invalid_request", "request body must be a JSON object");
  }
  if (!body || typeof body !== "object" || Array.isArray(body)) {
    return oauthError("invalid_request", "request body must be a JSON object");
  }

  const rawToken = body.bootstrap_token;
  if (typeof rawToken !== "string" || !rawToken.startsWith("mcpx_boot_") || rawToken.length < 20) {
    return oauthError("invalid_request", "bootstrap_token is required");
  }
  const resourceParam = body.resource;
  if (resourceParam !== undefined && resourceParam !== null && typeof resourceParam !== "string") {
    return oauthError("invalid_target", "resource must be a string");
  }
  const resourceCheck = validateResource(resourceParam);
  if (!resourceCheck.ok) {
    return oauthError("invalid_target", resourceCheck.error);
  }

  const bootHash = await sha256Hex(rawToken);
  const bootKey = `boot:${bootHash}`;
  const usedKey = `used_boot:${bootHash}`;

  // Replay guard: reject any previously consumed bootstrap token.
  const usedMarker = await env.OAUTH_KV.get<UsedMarker>(usedKey, "json");
  if (usedMarker) {
    return oauthError("invalid_grant", "bootstrap token was already consumed");
  }

  const record = await env.OAUTH_KV.get<BootstrapRecord>(bootKey, "json");
  if (!record || record.used) {
    return oauthError("invalid_grant", "unknown or expired bootstrap token");
  }

  const now = Math.floor(Date.now() / 1000);
  // Delete-before-issue atomic consumption guard.
  await env.OAUTH_KV.put(
    usedKey,
    JSON.stringify({
      family_id: record.family_id,
      agent_id: record.agent_id,
      client_id: record.client_id,
      used_at: now,
    } satisfies UsedMarker),
    { expirationTtl: BOOTSTRAP_MAX_TTL_S + 3600 },
  );
  await env.OAUTH_KV.delete(bootKey);

  if (record.expires_at <= now) {
    return oauthError("invalid_grant", "bootstrap token expired");
  }
  if (resourceParam !== undefined && resourceParam !== null && resourceCheck.resource !== record.resource) {
    return oauthError("invalid_target", "resource does not match the bootstrap grant");
  }
  const revokedReason = await isFamilyOrAgentRevoked(env, record.family_id, record.agent_id);
  if (revokedReason) {
    return oauthError("invalid_grant", revokedReason);
  }

  const clientId =
    typeof body.client_id === "string" && body.client_id.trim().length > 0 && body.client_id.trim().length <= 128
      ? body.client_id.trim()
      : record.client_id;

  if (record.launchpad_owner_grant === true && clientId !== record.client_id) {
    return oauthError("invalid_grant", "client_id does not match the private bootstrap grant");
  }
  if (record.id_owner_grant === true && clientId !== record.client_id) {
    return oauthError("invalid_grant", "client_id does not match the private bootstrap grant");
  }
  return issueTokens(env, {
    client_id: clientId,
    launchpad_owner_grant: record.launchpad_owner_grant,
    id_owner_grant: record.id_owner_grant,
    agent_id: record.agent_id,
    seat: record.seat,
    resource: record.resource,
    scope: record.scope,
    repos: record.repos,
    installations: record.installations,
    capabilities: record.capabilities,
    family_id: record.family_id,
    token_ttl_s: record.token_ttl_s,
  });
}

// ---------------------------------------------------------------------------
// /mcp bearer validation (F20).

export async function authenticateAccessToken(
  request: Request,
  env: OAuthEnv & { MACHINE_BEARER?: string },
): Promise<AuthResult> {
  const authorization = request.headers.get("authorization");
  const bearerMatch = authorization ? /^Bearer\s+(.+)$/i.exec(authorization) : null;
  if (!bearerMatch) {
    return { ok: false, status: 401, error: "invalid_token", reason: "missing or malformed Bearer token" };
  }
  const token = bearerMatch[1].trim();
  if (!token) {
    return { ok: false, status: 401, error: "invalid_token", reason: "empty Bearer token" };
  }

  const tokenHash = await sha256Hex(token);
  const record = await env.OAUTH_KV.get<TokenRecord>(`at:${tokenHash}`, "json");
  if (record) {
    if (record.revoked_at !== undefined) {
      return { ok: false, status: 401, error: "invalid_token", reason: "access token revoked" };
    }
    const revokedAt = await env.OAUTH_KV.get<RevokedMarker>(`revoked_at:${tokenHash}`, "json");
    if (revokedAt) {
      return { ok: false, status: 401, error: "invalid_token", reason: "access token revoked" };
    }
    const revokedReason = await isFamilyOrAgentRevoked(env, record.family_id, record.agent_id);
    if (revokedReason) {
      return { ok: false, status: 401, error: "invalid_token", reason: revokedReason };
    }
    const now = Math.floor(Date.now() / 1000);
    const expiresAt = typeof record.expires_at === "number" ? record.expires_at : (record.exp ?? 0);
    if (expiresAt <= now) {
      return { ok: false, status: 401, error: "invalid_token", reason: "access token expired" };
    }
    if (!isAllowedResource(record.resource)) {
      return { ok: false, status: 403, error: "invalid_target", reason: "token audience does not match this resource" };
    }
    return {
      ok: true,
      tokenHash,
      source: "oauth",
      token: {
        ...record,
        repos: record.repos ?? [],
        installations: record.installations ?? [],
        capabilities: record.capabilities ?? [],
        expires_at: expiresAt,
      },
    };
  }

  // Explicit restricted-scope legacy service record for owner's MACHINE_BEARER.
  // Grants legacy bridge access only (scope "mcpx", zero fleet:* scopes, zero repos).
  const machineBearer = (env.MACHINE_BEARER ?? "").trim();
  if (machineBearer.length > 0 && timingSafeEqual(token, machineBearer)) {
    return {
      ok: true,
      tokenHash,
      source: "machine_bearer",
      token: {
        client_id: "machine-bearer",
        agent_id: "agt_machine_legacy",
        seat: "machine-legacy",
        resource: RESOURCE,
        scope: SCOPE,
        repos: [],
        installations: [],
        capabilities: ["mcpx:bridge:*"],
        family_id: "fam_machine_legacy",
        issued_at: 0,
        expires_at: Number.MAX_SAFE_INTEGER,
      },
    };
  }

  return { ok: false, status: 401, error: "invalid_token", reason: "unknown access token" };
}

export async function isValidAccessToken(env: OAuthEnv, token: string): Promise<boolean> {
  const req = new Request(RESOURCE, { headers: { authorization: `Bearer ${token}` } });
  const result = await authenticateAccessToken(req, env);
  return result.ok && result.source === "oauth";
}
