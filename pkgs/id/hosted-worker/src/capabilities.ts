// Fail-closed runtime capabilities diagnostic surface and Cloudflare
// error classifier (#28660, refs #27686).
//
// Design invariants:
// - Never expose secret values, tokens, caller directory entries or
//   counts, bucket names, D1 database IDs, CDN URLs, raw account IDs,
//   or upstream provider error bodies. Emit booleans, status enums,
//   numeric Cloudflare error codes, and static reason codes only.
// - Never claim an omitted binding "probed" a live Cloudflare control-
//   plane error: absent bindings report status "unconfigured" with an
//   optional `known_entitlement_code` pointing operators at the known
//   account-level blocker (e.g. 10121 for WFP, 10003 for R2 FedRAMP).
//   Explicitly passed `observedErrors` are classified via
//   `classifyCloudflareError()` into "unentitled" vs "transient_error".
// - Keep this module free of primary DO namespace identifiers so the
//   static routing boundary test stays strictly enforced.

import { frontDoorCallersFromEnv } from "./front-door-auth.ts";
import {
  isGraphSessionService,
  sessionContextConfigured,
  type GraphSessionEnv,
  type SessionContextSettings,
} from "./graph-session.ts";
import { migrationOperatorEnabled } from "./migration-operator.ts";
import type { HostedDirectoryDatabase } from "./persistent-account-directory.ts";
import {
  FailClosed,
  SUPPORTED_JURISDICTIONS,
  type BlobsEnv,
  type Jurisdiction,
  type ObjectNamespaceLike,
  type TenantWorkerNamespaceLike,
} from "./routing.ts";
import type { TenancyDatabase } from "./tenancy-registry.ts";
import type { WorldBlobsEnv } from "./world-blob-plane.ts";

export const CAPABILITIES_SCHEMA = "id-hosted-worker/capabilities/v1";

/** Documented Cloudflare account-level entitlement error codes (#28660). */
export const CF_ERROR_WFP_NOT_ENABLED = 10121;
export const CF_ERROR_R2_FEDRAMP_ACCESS_DENIED = 10003;

export interface QueueBindingLike {
  send(message: unknown, options?: unknown): Promise<unknown>;
}

/** Structural env view inspected by `/v1/capabilities`. All fields are
 * optional so diagnostics fail closed cleanly even on minimal deploys. */
export interface CapabilitiesEnv extends BlobsEnv, WorldBlobsEnv, GraphSessionEnv {
  TENANT_WORKERS?: TenantWorkerNamespaceLike;
  TENANT_OPS?: ObjectNamespaceLike;
  PUBLIC_PLANE?: ObjectNamespaceLike;
  TENANCY_DB?: TenancyDatabase;
  HOSTED_DIRECTORY?: HostedDirectoryDatabase;
  WORLD_SESSION_SERVICE?: { fetch(request: Request): Promise<Response> };
  QUEUES?: QueueBindingLike;
  FRONT_DOOR_CALLERS?: string;
  MIGRATION_OPERATOR_TOKEN?: string;
  TENANCY_REGISTRY_WRITE_TOKEN?: string;
  REBIND_SERVICE_PUBLIC_KEY?: string;
  WORLD_CALLER_CONTEXT_ISSUER?: string;
  ASSET_CDN_BASE_URL?: string;
  R2_SIGNED_URL_SECRET?: string;
  PUBLICATION_CAPABILITY_KEY?: string;
  PUBLICATION_CDN_KEY?: string;
}

export type CloudflareErrorKind =
  | "wfp_unentitled"
  | "fedramp_unentitled"
  | "transient_http"
  | "transient_network"
  | "auth_or_permission"
  | "configuration"
  | "unknown";

export interface ClassifiedCloudflareError {
  kind: CloudflareErrorKind;
  retryable: boolean;
  entitled: boolean;
  httpStatus: number | null;
  cfCode: number | null;
  reason: string;
}

export type CapabilityStatus = "available" | "unconfigured" | "misconfigured" | "unentitled" | "transient_error";

export interface CapabilityEntry {
  status: CapabilityStatus;
  configured: boolean;
  fail_closed: boolean;
  reason: string;
  retryable?: boolean;
  cf_error_code?: number;
  known_entitlement_code?: number;
}

export interface JurisdictionCapabilities {
  user_blobs: CapabilityEntry;
  world_blobs: CapabilityEntry;
  available: boolean;
}

export type ObservableCapabilityKey =
  | "tenant_workers"
  | "blobs_us"
  | "blobs_eu"
  | "blobs_fedramp"
  | "world_blobs_us"
  | "world_blobs_eu"
  | "world_blobs_fedramp"
  | "queues";

export interface CapabilitiesOptions {
  /** Whether the Worker's primary per-user DO namespace is bound and usable. */
  hasPrimaryUserNamespace: boolean;
  /** Optional observed API/binding errors keyed by capability. */
  observedErrors?: Partial<Record<ObservableCapabilityKey, unknown>>;
}

export interface CapabilitiesReport {
  schema: typeof CAPABILITIES_SCHEMA;
  overall: "ready" | "degraded" | "fail_closed";
  fail_closed: boolean;
  jurisdictions: Record<Jurisdiction, JurisdictionCapabilities>;
  bindings: {
    user_do: CapabilityEntry;
    tenant_ops: CapabilityEntry;
    public_plane: CapabilityEntry;
    tenancy_db: CapabilityEntry;
    hosted_directory: CapabilityEntry;
    tenant_workers: CapabilityEntry;
    world_session_service: CapabilityEntry;
    graph_session_service: CapabilityEntry;
    queues: CapabilityEntry;
  };
  auth: {
    front_door_callers: CapabilityEntry;
    migration_operator: CapabilityEntry;
    tenancy_registry_write: CapabilityEntry;
    rebind_service_key: CapabilityEntry;
    world_caller_context: CapabilityEntry;
    graph_caller_context: CapabilityEntry;
  };
  secrets_and_urls: {
    asset_cdn_base_url: CapabilityEntry;
    r2_signed_url_secret: CapabilityEntry;
    publication_capability_key: CapabilityEntry;
    publication_cdn_key: CapabilityEntry;
  };
  available_jurisdictions: Jurisdiction[];
  unavailable_jurisdictions: Jurisdiction[];
}

const KNOWN_ENTITLEMENT_CODES: Partial<Record<ObservableCapabilityKey, number>> = {
  tenant_workers: CF_ERROR_WFP_NOT_ENABLED,
  blobs_fedramp: CF_ERROR_R2_FEDRAMP_ACCESS_DENIED,
  world_blobs_fedramp: CF_ERROR_R2_FEDRAMP_ACCESS_DENIED,
};

const NETWORK_ERROR_RE =
  /\b(fetch failed|network|timeout|timed out|econnreset|econnrefused|etimedout|enotfound|eai_again|socket hang up|service unavailable|temporarily unavailable|try again)\b/i;

const TOKEN_RE = /^\S{1,4096}$/;
const HEX_ED25519_KEY_RE = /^[0-9a-f]{64}$/;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function asFiniteNumber(value: unknown): number | null {
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (typeof value === "string" && /^\d+$/.test(value.trim())) return Number(value.trim());
  return null;
}

interface ExtractedErrorSignals {
  httpStatus: number | null;
  cfCodes: number[];
  names: string[];
  messages: string[];
  failClosed: FailClosed | null;
}

function safeGet(obj: Record<string, unknown>, key: string): unknown {
  try {
    return obj[key];
  } catch {
    return undefined;
  }
}

function extractErrorSignals(error: unknown): ExtractedErrorSignals {
  let httpStatus: number | null = null;
  const cfCodes: number[] = [];
  const names: string[] = [];
  const messages: string[] = [];
  let failClosed: FailClosed | null = null;

  let current: unknown = error;
  for (let depth = 0; depth < 4 && current !== undefined && current !== null; depth++) {
    if (typeof current === "string") {
      messages.push(current);
      break;
    }
    if (!isRecord(current)) break;
    if (failClosed === null && current instanceof FailClosed) failClosed = current;
    if (httpStatus === null) {
      httpStatus = asFiniteNumber(safeGet(current, "status")) ?? asFiniteNumber(safeGet(current, "statusCode"));
    }
    const directCode = asFiniteNumber(safeGet(current, "cfCode")) ?? asFiniteNumber(safeGet(current, "code"));
    if (directCode !== null && !cfCodes.includes(directCode)) cfCodes.push(directCode);
    const errorsVal = safeGet(current, "errors");
    if (Array.isArray(errorsVal)) {
      for (const entry of errorsVal) {
        if (!isRecord(entry)) continue;
        const entryCode = asFiniteNumber(safeGet(entry, "code"));
        if (entryCode !== null && !cfCodes.includes(entryCode)) cfCodes.push(entryCode);
        const entryMsg = safeGet(entry, "message");
        if (typeof entryMsg === "string") messages.push(entryMsg);
      }
    }
    const nameVal = safeGet(current, "name");
    if (typeof nameVal === "string") names.push(nameVal);
    const msgVal = safeGet(current, "message");
    if (typeof msgVal === "string") messages.push(msgVal);
    current = safeGet(current, "cause");
  }

  // Fallback extraction only for explicit `code <num>` or `"code": <num>` markers in message strings.
  for (const msg of messages) {
    const codeMatch = /\bcode["']?\s*[:=]?\s*["']?(10121|10003)\b/i.exec(msg);
    if (codeMatch) {
      const parsed = Number(codeMatch[1]);
      if (!cfCodes.includes(parsed)) cfCodes.push(parsed);
    }
  }

  return { httpStatus, cfCodes, names, messages, failClosed };
}

/**
 * Classify a Cloudflare API, R2, WFP, or binding error without leaking
 * raw error text, tokens, account IDs, or upstream provider bodies.
 *
 * Precedence:
 * - HTTP 429 / 5xx -> transient_http (retryable)
 * - WFP code 10121 (on non-5xx / no-status) -> wfp_unentitled (not retryable)
 * - R2 FedRAMP code 10003 (on non-5xx / no-status) -> fedramp_unentitled (not retryable)
 * - FailClosed -> configuration or auth_or_permission
 * - Other HTTP 401/403 -> auth_or_permission (not retryable)
 * - Network/timeout failures -> transient_network (retryable)
 */
export function classifyCloudflareError(error: unknown): ClassifiedCloudflareError {
  const { httpStatus, cfCodes, names, messages, failClosed } = extractErrorSignals(error);
  const primaryCfCode = cfCodes.length > 0 ? cfCodes[0]! : null;

  if (httpStatus === 429 || (httpStatus !== null && httpStatus >= 500 && httpStatus <= 599)) {
    if (failClosed !== null) {
      return {
        kind: "configuration",
        retryable: false,
        entitled: true,
        httpStatus: failClosed.status,
        cfCode: null,
        reason: failClosed.code,
      };
    }
    return {
      kind: "transient_http",
      retryable: true,
      entitled: true,
      httpStatus,
      cfCode: primaryCfCode,
      reason: httpStatus === 429 ? "rate_limited" : "upstream_5xx",
    };
  }

  if (cfCodes.includes(CF_ERROR_WFP_NOT_ENABLED)) {
    return {
      kind: "wfp_unentitled",
      retryable: false,
      entitled: false,
      httpStatus,
      cfCode: CF_ERROR_WFP_NOT_ENABLED,
      reason: "wfp_not_enabled",
    };
  }

  if (cfCodes.includes(CF_ERROR_R2_FEDRAMP_ACCESS_DENIED)) {
    return {
      kind: "fedramp_unentitled",
      retryable: false,
      entitled: false,
      httpStatus,
      cfCode: CF_ERROR_R2_FEDRAMP_ACCESS_DENIED,
      reason: "r2_fedramp_access_denied",
    };
  }

  if (failClosed !== null) {
    return {
      kind: failClosed.status === 401 || failClosed.status === 403 ? "auth_or_permission" : "configuration",
      retryable: false,
      entitled: failClosed.status !== 403,
      httpStatus: failClosed.status,
      cfCode: null,
      reason: failClosed.code,
    };
  }

  if (httpStatus === 401 || httpStatus === 403) {
    return {
      kind: "auth_or_permission",
      retryable: false,
      entitled: false,
      httpStatus,
      cfCode: primaryCfCode,
      reason: httpStatus === 401 ? "unauthorized" : "forbidden",
    };
  }

  if (
    names.some((n) => n === "TypeError" || n === "AbortError" || n === "TimeoutError") ||
    messages.some((m) => NETWORK_ERROR_RE.test(m))
  ) {
    return {
      kind: "transient_network",
      retryable: true,
      entitled: true,
      httpStatus,
      cfCode: primaryCfCode,
      reason: "network_error",
    };
  }

  return {
    kind: "unknown",
    retryable: false,
    entitled: true,
    httpStatus,
    cfCode: primaryCfCode,
    reason: "unclassified_error",
  };
}

function available(): CapabilityEntry {
  return { status: "available", configured: true, fail_closed: false, reason: "configured" };
}

function unavailable(
  status: "unconfigured" | "misconfigured",
  reason: string,
  knownEntitlementCode?: number,
): CapabilityEntry {
  return knownEntitlementCode !== undefined
    ? { status, configured: false, fail_closed: true, reason, known_entitlement_code: knownEntitlementCode }
    : { status, configured: false, fail_closed: true, reason };
}

function applyObservedError(
  entry: CapabilityEntry,
  key: ObservableCapabilityKey,
  observedErrors?: Partial<Record<ObservableCapabilityKey, unknown>>,
): CapabilityEntry {
  if (!observedErrors || !Object.prototype.hasOwnProperty.call(observedErrors, key)) return entry;
  const error = observedErrors[key];
  if (error === undefined) return entry;
  const classified = classifyCloudflareError(error);
  if (classified.kind === "wfp_unentitled" || classified.kind === "fedramp_unentitled") {
    return {
      status: "unentitled",
      configured: false,
      fail_closed: true,
      retryable: false,
      reason: classified.reason,
      ...(classified.cfCode !== null ? { cf_error_code: classified.cfCode } : {}),
    };
  }
  if (classified.retryable) {
    return {
      status: "transient_error",
      configured: entry.configured,
      fail_closed: true,
      retryable: true,
      reason: classified.reason,
      ...(classified.cfCode !== null ? { cf_error_code: classified.cfCode } : {}),
    };
  }
  if (classified.kind === "auth_or_permission") {
    return {
      status: "misconfigured",
      configured: entry.configured,
      fail_closed: true,
      retryable: false,
      reason: classified.reason,
      ...(classified.cfCode !== null ? { cf_error_code: classified.cfCode } : {}),
    };
  }
  if (classified.cfCode !== null) {
    return { ...entry, cf_error_code: classified.cfCode };
  }
  return entry;
}

function hasR2BucketShape(value: unknown): boolean {
  if (!isRecord(value)) return false;
  return (
    typeof value.head === "function" &&
    typeof value.get === "function" &&
    typeof value.put === "function" &&
    typeof value.delete === "function"
  );
}

function hasWorldR2BucketShape(value: unknown): boolean {
  return hasR2BucketShape(value) && isRecord(value) && typeof value.list === "function";
}

function checkBinding(
  value: unknown,
  predicate: (v: unknown) => boolean,
  reason: string,
  knownEntitlementCode?: number,
): CapabilityEntry {
  if (value === undefined || value === null) return unavailable("unconfigured", reason, knownEntitlementCode);
  return predicate(value) ? available() : unavailable("misconfigured", reason, knownEntitlementCode);
}

function checkSecretToken(value: unknown, unconfiguredReason: string, misconfiguredReason: string): CapabilityEntry {
  if (value === undefined || (typeof value === "string" && value.trim() === "")) {
    return unavailable("unconfigured", unconfiguredReason);
  }
  if (typeof value === "string" && TOKEN_RE.test(value)) return available();
  return unavailable("misconfigured", misconfiguredReason);
}

function checkHexKey(value: unknown, unconfiguredReason: string, misconfiguredReason: string): CapabilityEntry {
  if (value === undefined || (typeof value === "string" && value.trim() === "")) {
    return unavailable("unconfigured", unconfiguredReason);
  }
  if (typeof value === "string" && HEX_ED25519_KEY_RE.test(value)) return available();
  return unavailable("misconfigured", misconfiguredReason);
}

function checkHttpsBaseUrl(value: unknown, unconfiguredReason: string, misconfiguredReason: string): CapabilityEntry {
  if (value === undefined || (typeof value === "string" && value.trim() === "")) {
    return unavailable("unconfigured", unconfiguredReason);
  }
  if (typeof value !== "string") return unavailable("misconfigured", misconfiguredReason);
  try {
    const parsed = new URL(value.trim());
    if (parsed.protocol === "https:" && parsed.hostname !== "") return available();
  } catch {
    // Fall through to misconfigured without echoing the value.
  }
  return unavailable("misconfigured", misconfiguredReason);
}

function checkFrontDoorCallers(raw: string | undefined): CapabilityEntry {
  try {
    frontDoorCallersFromEnv(raw);
    return available();
  } catch (error) {
    if (error instanceof FailClosed) {
      return error.code === "front_door_auth_unconfigured"
        ? unavailable("unconfigured", error.code)
        : unavailable("misconfigured", error.code);
    }
    return unavailable("misconfigured", "front_door_auth_misconfigured");
  }
}

function checkCallerContext(kind: "world" | "graph", env: CapabilitiesEnv): CapabilityEntry {
  const settings: SessionContextSettings =
    kind === "graph"
      ? {
          secret: env.GRAPH_CALLER_CONTEXT_SECRET,
          issuer: env.GRAPH_CALLER_CONTEXT_ISSUER,
          audience: env.GRAPH_CALLER_CONTEXT_AUDIENCE,
        }
      : {
          secret: env.WORLD_CALLER_CONTEXT_SECRET,
          issuer: env.WORLD_CALLER_CONTEXT_ISSUER,
          audience: env.WORLD_CALLER_CONTEXT_AUDIENCE,
        };
  const allBlank = Object.values(settings).every(
    (value) => value === undefined || (typeof value === "string" && value.trim() === ""),
  );
  if (allBlank) return unavailable("unconfigured", kind + "_session_unavailable");
  return sessionContextConfigured(settings, kind === "graph" ? env : undefined)
    ? available()
    : unavailable("misconfigured", kind + "_caller_context_misconfigured");
}

function userBlobEntry(
  env: CapabilitiesEnv,
  jurisdiction: Jurisdiction,
  observedErrors?: CapabilitiesOptions["observedErrors"],
): CapabilityEntry {
  const key = `blobs_${jurisdiction}` as const;
  const binding = jurisdiction === "us" ? env.BLOBS_US : jurisdiction === "eu" ? env.BLOBS_EU : env.BLOBS_FEDRAMP;
  const base = checkBinding(binding, hasR2BucketShape, "blobs_unavailable", KNOWN_ENTITLEMENT_CODES[key]);
  return applyObservedError(base, key, observedErrors);
}

function worldBlobEntry(
  env: CapabilitiesEnv,
  jurisdiction: Jurisdiction,
  observedErrors?: CapabilitiesOptions["observedErrors"],
): CapabilityEntry {
  const key = `world_blobs_${jurisdiction}` as const;
  const binding =
    jurisdiction === "us" ? env.WORLD_BLOBS_US : jurisdiction === "eu" ? env.WORLD_BLOBS_EU : env.WORLD_BLOBS_FEDRAMP;
  const base = checkBinding(binding, hasWorldR2BucketShape, "world_blobs_unavailable", KNOWN_ENTITLEMENT_CODES[key]);
  return applyObservedError(base, key, observedErrors);
}

/**
 * Build a structured, non-secret capability report describing which
 * bindings, jurisdictions, auth gates, and optional tiers are available
 * versus failing closed.
 */
export function buildCapabilitiesReport(env: CapabilitiesEnv, options: CapabilitiesOptions): CapabilitiesReport {
  const observed = options.observedErrors;
  const jurisdictions = {} as Record<Jurisdiction, JurisdictionCapabilities>;
  const availableJurisdictions: Jurisdiction[] = [];
  const unavailableJurisdictions: Jurisdiction[] = [];

  for (const jurisdiction of SUPPORTED_JURISDICTIONS) {
    const userBlobs = userBlobEntry(env, jurisdiction, observed);
    const worldBlobs = worldBlobEntry(env, jurisdiction, observed);
    const isAvailable = userBlobs.status === "available" && worldBlobs.status === "available";
    jurisdictions[jurisdiction] = {
      user_blobs: userBlobs,
      world_blobs: worldBlobs,
      available: isAvailable,
    };
    if (isAvailable) availableJurisdictions.push(jurisdiction);
    else unavailableJurisdictions.push(jurisdiction);
  }

  const bindings = {
    user_do: options.hasPrimaryUserNamespace ? available() : unavailable("unconfigured", "jurisdiction_unavailable"),
    tenant_ops: checkBinding(
      env.TENANT_OPS,
      (v) => isRecord(v) && typeof v.get === "function",
      "tenant_ops_unavailable",
    ),
    public_plane: checkBinding(
      env.PUBLIC_PLANE,
      (v) => isRecord(v) && typeof v.get === "function",
      "publication_unavailable",
    ),
    tenancy_db: checkBinding(
      env.TENANCY_DB,
      (v) => isRecord(v) && typeof v.prepare === "function",
      "tenancy_db_unavailable",
    ),
    hosted_directory: checkBinding(
      env.HOSTED_DIRECTORY,
      (v) => isRecord(v) && typeof v.prepare === "function",
      "directory_unavailable",
    ),
    tenant_workers: applyObservedError(
      checkBinding(
        env.TENANT_WORKERS,
        (v) => isRecord(v) && typeof v.get === "function",
        "tenant_worker_unavailable",
        KNOWN_ENTITLEMENT_CODES.tenant_workers,
      ),
      "tenant_workers",
      observed,
    ),
    world_session_service: checkBinding(
      env.WORLD_SESSION_SERVICE,
      (v) => isRecord(v) && typeof v.fetch === "function",
      "world_session_unavailable",
    ),
    graph_session_service: checkBinding(env.GRAPH_SESSION_SERVICE, isGraphSessionService, "graph_session_unavailable"),
    queues: applyObservedError(
      checkBinding(env.QUEUES, (v) => isRecord(v) && typeof v.send === "function", "queues_unavailable"),
      "queues",
      observed,
    ),
  };

  const auth = {
    front_door_callers: checkFrontDoorCallers(env.FRONT_DOOR_CALLERS),
    migration_operator: migrationOperatorEnabled(env)
      ? available()
      : unavailable("unconfigured", "migration_operator_disabled"),
    tenancy_registry_write: checkSecretToken(
      env.TENANCY_REGISTRY_WRITE_TOKEN,
      "registry_write_unconfigured",
      "registry_write_misconfigured",
    ),
    rebind_service_key: checkHexKey(
      env.REBIND_SERVICE_PUBLIC_KEY,
      "rebind_service_unconfigured",
      "rebind_service_misconfigured",
    ),
    world_caller_context: checkCallerContext("world", env),
    graph_caller_context: checkCallerContext("graph", env),
  };

  const secretsAndUrls = {
    asset_cdn_base_url: checkHttpsBaseUrl(env.ASSET_CDN_BASE_URL, "asset_cdn_unconfigured", "asset_cdn_misconfigured"),
    r2_signed_url_secret: checkSecretToken(
      env.R2_SIGNED_URL_SECRET,
      "r2_signed_url_secret_unconfigured",
      "r2_signed_url_secret_misconfigured",
    ),
    publication_capability_key: checkSecretToken(
      env.PUBLICATION_CAPABILITY_KEY,
      "publication_capability_key_unconfigured",
      "publication_capability_key_misconfigured",
    ),
    publication_cdn_key: checkSecretToken(
      env.PUBLICATION_CDN_KEY,
      "publication_cdn_key_unconfigured",
      "publication_cdn_key_misconfigured",
    ),
  };

  const anyUserBlobAvailable = SUPPORTED_JURISDICTIONS.some(
    (jurisdiction) => jurisdictions[jurisdiction].user_blobs.status === "available",
  );
  const coreReady =
    bindings.user_do.status === "available" &&
    bindings.tenancy_db.status === "available" &&
    auth.front_door_callers.status === "available" &&
    anyUserBlobAvailable;

  const allEntries: CapabilityEntry[] = [
    ...Object.values(bindings),
    ...Object.values(auth),
    ...Object.values(secretsAndUrls),
    ...SUPPORTED_JURISDICTIONS.flatMap((j) => [jurisdictions[j].user_blobs, jurisdictions[j].world_blobs]),
  ];
  const allAvailable = allEntries.every((entry) => entry.status === "available");

  const overall: CapabilitiesReport["overall"] = !coreReady ? "fail_closed" : allAvailable ? "ready" : "degraded";

  return {
    schema: CAPABILITIES_SCHEMA,
    overall,
    fail_closed: !coreReady,
    jurisdictions,
    bindings,
    auth,
    secrets_and_urls: secretsAndUrls,
    available_jurisdictions: availableJurisdictions,
    unavailable_jurisdictions: unavailableJurisdictions,
  };
}

/** HTTP handler for `GET|HEAD /v1/capabilities`. Never leaks env secrets. */
export function handleCapabilitiesRequest(req: Request, env: CapabilitiesEnv, options: CapabilitiesOptions): Response {
  const headers = {
    "content-type": "application/json",
    "cache-control": "no-store",
  };
  if (req.method !== "GET" && req.method !== "HEAD") {
    return new Response(
      JSON.stringify({
        error: "method_not_allowed",
        message: "capabilities route requires GET or HEAD",
      }),
      { status: 405, headers: { ...headers, allow: "GET, HEAD" } },
    );
  }
  const report = buildCapabilitiesReport(env, options);
  return new Response(req.method === "HEAD" ? null : JSON.stringify(report), {
    status: 200,
    headers,
  });
}
