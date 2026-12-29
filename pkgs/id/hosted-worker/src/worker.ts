// Hosted data-plane front door (#5199) with owner-scoped tenancy
// routes (#15481) and public-plane publication routes (#12807).
//
// Authenticates the caller and resolves its account/binding to its
// per-user Durable Object. Caller authentication lives HERE (#15479,
// front-door-auth.ts): the request's bearer credential is resolved
// server-side, through the caller directory, to the one binding and
// jurisdiction it may act for, and routing uses only that resolved
// record — the central tenancy registry then decides whether that
// binding/account exists and is active. The binding ceremony itself
// lives upstream (pkgs/id/src/hosted_binding.rs). Client-supplied
// X-Binding-Id / X-Jurisdiction grant nothing on their own and are
// refused when they disagree with the resolved record. This door
// strips every client-supplied internal header (and the credential
// itself), and routes only through the jurisdiction-restricted
// namespace (routing.ts).
// No Iroh QUIC runs inside the Worker (issue excludes).
//
// Tenancy routes (/v1/tenant/*) ride the same authenticated edge:
// caller authentication (#15479) and the central registry check
// gate them, and the entry point mints the TenantOpsDO owner actor
// from the authenticated binding —
// operator and platform roles are not minted here (their auth story
// is #13710), so control-plane writes beyond owner scope fail closed
// inside the DO's own role check.

import { parseTenantWorkerLimits, TENANT_WORKER_RETRY_AFTER_SECONDS } from "./tenant-worker-limits.ts";
import {
  FailClosed,
  SUPPORTED_JURISDICTIONS,
  publicPlaneStub,
  tenantOpsStub,
  userStub,
  type ObjectNamespaceLike,
  type TenantWorkerNamespaceLike,
  parseBindingId,
  parseJurisdiction,
  tenantWorkerStub,
} from "./routing.ts";
import { HDR_PUBLICATION_PUBLISHER, HDR_PUBLICATION_SWEEP } from "./public-plane-do.ts";
import { authenticateFrontDoor, cachedFrontDoorCallersFromEnv, type FrontDoorCaller } from "./front-door-auth.ts";
import {
  mintWorldCallerContext,
  WORLD_CALLER_CONTEXT_HEADER,
  type WorldCallerContextConfig,
} from "./world-caller-context.ts";
import { TenancyRegistry, type TenancyDatabase } from "./tenancy-registry.ts";
import {
  HDR_REGISTRY_DROP,
  HDR_REGISTRY_STAMP,
  HDR_REGISTRY_VERIFIED,
  RegistryRowCache,
  dropRegistryStamp,
  HDR_REGISTRY_CACHED,
  REGISTRY_REPLAY_BODY_MAX,
  registryCacheTtl,
  registryStamp,
} from "./registry-stamp.ts";
import { PersistentHostedAccountDirectory, type HostedDirectoryDatabase } from "./persistent-account-directory.ts";
import { handleMigrationOperatorRequest, migrationOperatorEnabled } from "./migration-operator.ts";
import { workerMigrationPorts } from "./migration-coordinator.ts";
import { HDR_TENANT_DATABASE_ID } from "./tenant-worker-binding.ts";
import {
  HDR_BINDING,
  HDR_CSE,
  HDR_IROH,
  HDR_JURISDICTION,
  HDR_ROUTED,
  bodyTooLarge,
  requestBodyLimit,
} from "./user-do.ts";
import { FENCE_RETRY_AFTER_SECONDS, HDR_MIGRATION } from "./migration-fence.ts";
import { HDR_ACTOR_ID, HDR_ACTOR_ROLE, HDR_TRIGGER } from "./tenant-ops.ts";
import type { D1Binding } from "./d1-bridge-store.ts";
import { handleInitialBindingRequest } from "./initial-binding-route.ts";
import { handleRebindRequest } from "./rebind-route.ts";
import { handleCapabilitiesRequest, type CapabilitiesEnv } from "./capabilities.ts";

export { UserDO } from "./user-do.ts";
// The tenancy control plane's per-tenant operations object (E2 of
// #9083, #12797). Exported and bound so the platform knows the
// class; the front door routes only owner-scoped tenancy calls to
// it (below), behind the same authenticated edge as the data plane.
export { TenantOpsDO } from "./tenant-ops.ts";
// The public plane (component F, #12807): one object per
// jurisdiction hosting the public DB, the publication service and
// the GC sweeper. The front door routes /v1/publications/* to it
// behind the same authenticated edge as the tenancy routes, and
// the scheduled handler drives its GC sweep.
export { PublicPlaneDO } from "./public-plane-do.ts";
// The plaintext blob holder ledger (#29536): one object per
// (jurisdiction, hash shard), called only by UserDO and the scheduled
// handler with an internal header the front door never forwards.
export { BlobHolderDO } from "./blob-holder-do.ts";
/** The hourly trigger that runs only the holder and meter steps;
 * `23 *\/6 * * *` also runs the publication sweep (wrangler.toml). */
const BACKGROUND_CRON = "41 * * * *";
import { HDR_BLOB_HOLDER } from "./blob-holder-do.ts";
import { holderTick, type HolderDriverEnv } from "./blob-holder-backfill.ts";
import { HDR_METER_ROLLUP, meterTick, type MeterDriverEnv } from "./meter-rollup.ts";

import { graphSessionFetch, isGraphSessionPath, type GraphSessionEnv } from "./graph-session.ts";

interface Env extends CapabilitiesEnv, GraphSessionEnv {
  USERS: ObjectNamespaceLike;
  /** Workers for Platforms namespace containing one script per D1
   * tenant. The script name is derived only from the registry id. */
  TENANT_WORKERS?: TenantWorkerNamespaceLike;
  /** Per-request limits for tenant Worker scripts, as JSON with
   * `cpuMs` and `subRequests` (#30975). Unset means none. */
  TENANT_WORKER_LIMITS?: string;
  /** Present only inside a tenant-specific WFP script; used to reject
   * a request routed with another tenant's registry id. */
  TENANT_DB_ID?: string;
  /** Per-tenant D1 binding on a tenant-specific WFP script. */
  TENANT_DB?: D1Binding;
  /** Per-tenant operations objects, one per binding. Only the
   * owner-scoped routes below address them; a missing binding
   * fails closed like every other unconfigured seam. */
  TENANT_OPS: ObjectNamespaceLike;
  /** Per-jurisdiction public plane objects (#12807). A missing
   * binding fails closed like every other unconfigured seam. */
  PUBLIC_PLANE?: ObjectNamespaceLike;
  /** #29536: the plaintext blob holder ledger, swept by `scheduled`. */
  BLOB_HOLDERS?: ObjectNamespaceLike;
  /** "live" lets the scheduled driver promote holder shards to delete. */
  BLOB_HOLDER_GC?: string;
  /** Dedicated operator credential; unset keeps migration control disabled. */
  MIGRATION_OPERATOR_TOKEN?: string;
  /** The central account/binding registry. Missing configuration fails closed. */
  TENANCY_DB?: TenancyDatabase;
  /** #29625: how long, in ms, the front door may route a bodyless
   * data-plane request on a cached registry row. Absent or 0 is off. */
  REGISTRY_CACHE_TTL_MS?: string;
  /** Pinned binding-service key for signed central-registry rebind writes. */
  REBIND_SERVICE_PUBLIC_KEY?: string;
  /** Shared write token for the login service's verified initial account/binding records. */
  TENANCY_REGISTRY_WRITE_TOKEN?: string;
  /** Transitional route projection; consulted only for migration state. */
  HOSTED_DIRECTORY?: HostedDirectoryDatabase;
  /** The front-door caller directory (#15479): a JSON array of
   * `{ token, bindingId, jurisdiction, irohId?, clientSideEncryption? }`
   * records. Absent means NO callers are admitted — the front door
   * fails closed for every non-operator request. */
  FRONT_DOOR_CALLERS?: string;
  /** Authenticated Rust world-session service. Optional until the
   * service is provisioned; a missing binding denies world sessions. */
  WORLD_SESSION_SERVICE?: { fetch(request: Request): Promise<Response> };
  /** Dedicated HMAC key and fixed claims for the short-lived service context.
   * These are secrets/configuration, not caller-controlled request fields. */
  WORLD_CALLER_CONTEXT_SECRET?: string;
  WORLD_CALLER_CONTEXT_ISSUER?: string;
  WORLD_CALLER_CONTEXT_AUDIENCE?: string;
  USER_CEILING_BYTES?: string;
}

// The routing header constant is imported from tenant-worker-binding.ts
// by whoever needs it. The Worker entry module exports only handlers and
// Durable Object classes: workerd refuses any other export at startup.

/** Tenant WFP scripts are reachable only through the authenticated
 * platform front door. The front door consumes caller auth and sets
 * this internal routing context; the script verifies it against its
 * immutable plain-text deployment binding before touching its DO. */
async function tenantWorkerFetch(req: Request, env: Env): Promise<Response> {
  const databaseId = env.TENANT_DB_ID;
  if (!databaseId || req.headers.get(HDR_TENANT_DATABASE_ID) !== databaseId) {
    throw new FailClosed(
      503,
      "tenant_worker_mismatch",
      "tenant Worker binding does not match the routed database; failing closed",
    );
  }
  if (req.headers.has("authorization") || req.headers.get(HDR_ROUTED) !== "restricted") {
    throw new FailClosed(403, "invalid_tenant_worker_route", "tenant Worker accepts only front-door routed requests");
  }
  if (!env.TENANT_DB) {
    throw new FailClosed(503, "tenant_worker_unbound", "tenant Worker has no D1 binding; failing closed");
  }
  const bindingId = parseBindingId(req.headers.get(HDR_BINDING));
  const jurisdiction = parseJurisdiction(req.headers.get(HDR_JURISDICTION));
  const headers = new Headers(req.headers);
  headers.delete(HDR_TENANT_DATABASE_ID);
  const hasBody = req.method !== "GET" && req.method !== "HEAD";
  const forwarded = new Request(req.url, {
    method: req.method,
    headers,
    body: hasBody ? (req.body ?? undefined) : undefined,
    duplex: "half",
  } as RequestInit);
  const stub = userStub(env.USERS, bindingId, jurisdiction);
  return await stub.fetch(forwarded);
}

function json(body: unknown, status = 200, extra: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", ...extra },
  });
}

/** Route an owner-scoped tenancy call to the caller's own
 * TenantOpsDO (#15481). The stub comes from the routing module's
 * jurisdiction-restricted helper — this front door never derives
 * IDs or stubs itself (#3400) — named by the authenticated
 * binding, and the owner actor is minted from that same context:
 * the DO's own role check (owner id === object name) then confines
 * every effect to the caller's own tenant. Client-supplied actor
 * headers are stripped — like every other internal header on this
 * door, they are never trusted from a client. Unknown tenancy
 * paths are answered by the DO itself with an explicit 404. */
async function tenantOpsFetch(
  ns: ObjectNamespaceLike,
  bindingId: string,
  jurisdiction: Parameters<typeof tenantOpsStub>[2],
  req: Request,
  hasBody: boolean,
): Promise<Response> {
  const stub = tenantOpsStub(ns, bindingId, jurisdiction);
  const headers = new Headers(req.headers);
  headers.delete("x-binding-id");
  headers.delete("x-jurisdiction");
  // The caller credential (#15479) is consumed at this door; it is
  // never forwarded into the tenant's object.
  headers.delete("authorization");
  headers.delete(HDR_ACTOR_ROLE);
  headers.delete(HDR_ACTOR_ID);
  headers.delete(HDR_TRIGGER);
  headers.delete("x-hosted-front-door");
  headers.set("x-hosted-front-door", "1");
  headers.set(HDR_ACTOR_ROLE, "owner");
  headers.set(HDR_ACTOR_ID, bindingId);
  const forwarded = new Request(req.url, {
    method: req.method,
    headers,
    body: hasBody ? (req.body ?? undefined) : undefined,
    duplex: "half",
  } as RequestInit);
  return await stub.fetch(forwarded);
}

/** Data-plane requests that only read. A suspended or export-only
 * tenant keeps these (§4: suspension must not look like loss, and
 * export stays open); everything else is a write. The bridge
 * WebSocket counts as a write: a session can push. */
function isDataPlaneRead(method: string, path: string): boolean {
  if (method === "GET" || method === "HEAD")
    return path !== "/v1/bridge/ws" && path !== "/ws/world" && !isGraphSessionPath(path);
  return method === "POST" && path === "/v1/bridge/pull";
}

/** The front door's refusal for a tenant's lifecycle state
 * (#15538), or null to let the request through. Applies to
 * publication and data-plane traffic, never to `/v1/tenant/*`.
 * A binding with no tenant row, or in any other state, is
 * unaffected. */
function tenantStateRefusal(state: string | null, method: string, path: string): FailClosed | null {
  if (state === "deleting" || state === "deleted") {
    return new FailClosed(403, "tenant_deleted", "the tenant is being deleted; its data plane is closed");
  }
  if (state === "suspended" || state === "export_only") {
    if (isDataPlaneRead(method, path)) return null;
    return state === "suspended"
      ? new FailClosed(
          403,
          "tenant_suspended",
          "the tenant is suspended; reads and export stay open, writes are refused",
        )
      : new FailClosed(
          403,
          "tenant_export_only",
          "the tenant is export-only; reads and export stay open, writes are refused",
        );
  }
  return null;
}

/** Route a publication call to the jurisdiction's PublicPlaneDO
 * (#12807). The stub comes from the routing module's
 * jurisdiction-restricted helper — this front door never derives
 * IDs or stubs itself (#3400) — and the publisher is minted from
 * the authenticated binding: client-supplied publisher and sweep
 * headers are stripped, like every other internal header on this
 * door, and the sweep header is never set here at all (only the
 * scheduled handler sets it, on a stub call it constructs itself). */
async function publicationFetch(
  ns: ObjectNamespaceLike,
  bindingId: string,
  jurisdiction: Parameters<typeof publicPlaneStub>[1],
  req: Request,
  hasBody: boolean,
): Promise<Response> {
  const stub = publicPlaneStub(ns, jurisdiction);
  const headers = new Headers(req.headers);
  headers.delete("x-binding-id");
  headers.delete("x-jurisdiction");
  // The caller credential (#15479) is consumed at this door; it is
  // never forwarded into the public plane object.
  headers.delete("authorization");
  headers.delete(HDR_PUBLICATION_PUBLISHER);
  headers.delete(HDR_PUBLICATION_SWEEP);
  headers.set(HDR_PUBLICATION_PUBLISHER, bindingId);
  const forwarded = new Request(req.url, {
    method: req.method,
    headers,
    body: hasBody ? (req.body ?? undefined) : undefined,
    duplex: "half",
  } as RequestInit);
  return await stub.fetch(forwarded);
}

function isWorldSessionPath(pathname: string): boolean {
  return pathname === "/ws/world" || pathname === "/id/session" || pathname.startsWith("/id/session/");
}

function validWorldSessionTransport(request: Request): boolean {
  const url = new URL(request.url);
  if (url.pathname === "/ws/world") {
    return request.method === "GET" && request.headers.get("upgrade")?.toLowerCase() === "websocket";
  }
  const sessionPath = /^\/id\/session\/[^/]+$/.test(url.pathname);
  const streamPath = /^\/id\/session\/[^/]+\/stream$/.test(url.pathname);
  return (
    (sessionPath && (request.method === "POST" || request.method === "DELETE")) ||
    (streamPath && request.method === "GET")
  );
}

function worldCallerContextConfig(env: Env): WorldCallerContextConfig {
  const secret = env.WORLD_CALLER_CONTEXT_SECRET;
  const issuer = env.WORLD_CALLER_CONTEXT_ISSUER;
  const audience = env.WORLD_CALLER_CONTEXT_AUDIENCE;
  if (
    typeof secret !== "string" ||
    new TextEncoder().encode(secret).byteLength < 32 ||
    typeof issuer !== "string" ||
    issuer.trim() === "" ||
    typeof audience !== "string" ||
    audience.trim() === ""
  ) {
    throw new FailClosed(503, "world_session_unavailable", "world caller context is not configured; failing closed");
  }
  return { secret: new TextEncoder().encode(secret), issuer, audience };
}

function withoutCallerOverrides(url: URL): URL {
  const stripped = new URL(url);
  for (const key of [...stripped.searchParams.keys()]) {
    const normalized = key.toLowerCase().replace(/[-_]/g, "");
    if (
      normalized.includes("jurisdiction") ||
      normalized.includes("binding") ||
      normalized.includes("caller") ||
      normalized.includes("partition") ||
      normalized === "region"
    ) {
      stripped.searchParams.delete(key);
    }
  }
  return stripped;
}

/** Forward the existing Rust session transports only after the trusted
 * front door has authenticated the bearer and checked the active binding.
 * The service binding is optional and this module never provisions it. */
async function worldSessionFetch(
  request: Request,
  env: Env,
  caller: FrontDoorCaller,
  jurisdiction: FrontDoorCaller["jurisdiction"],
): Promise<Response> {
  const service = env.WORLD_SESSION_SERVICE;
  if (!service || typeof service.fetch !== "function") {
    throw new FailClosed(503, "world_session_unavailable", "world session service is not configured; failing closed");
  }
  if (!validWorldSessionTransport(request)) {
    throw new FailClosed(404, "world_session_not_found", "world session not found");
  }

  const config = worldCallerContextConfig(env);
  let callerContext: string;
  try {
    callerContext = await mintWorldCallerContext({ ...caller, jurisdiction }, config, Math.floor(Date.now() / 1000));
  } catch {
    throw new FailClosed(503, "world_session_unavailable", "world caller context could not be minted; failing closed");
  }

  const headers = new Headers(request.headers);
  for (const name of [
    "authorization",
    "x-binding-id",
    "x-jurisdiction",
    "x-iroh-id",
    HDR_IROH,
    "x-client-side-encryption",
    HDR_CSE,
    HDR_MIGRATION,
    HDR_ROUTED,
    HDR_TENANT_DATABASE_ID,
    WORLD_CALLER_CONTEXT_HEADER,
    "x-world-caller-context",
    "x-caller-context",
    "x-caller-jurisdiction",
  ]) {
    headers.delete(name);
  }
  for (const name of [...headers.keys()]) {
    const normalized = name.toLowerCase().replace(/[-_]/g, "");
    if (
      normalized.includes("jurisdiction") ||
      normalized.includes("binding") ||
      normalized.includes("caller") ||
      normalized.includes("partition")
    ) {
      headers.delete(name);
    }
  }
  headers.delete("host");
  headers.set(WORLD_CALLER_CONTEXT_HEADER, callerContext);

  const targetUrl = withoutCallerOverrides(new URL(request.url));
  targetUrl.protocol = "https:";
  targetUrl.hostname = "world-session.internal";
  targetUrl.port = "";
  targetUrl.username = "";
  targetUrl.password = "";
  const hasBody = request.method !== "GET" && request.method !== "HEAD";
  const forwarded = new Request(targetUrl.toString(), {
    method: request.method,
    headers,
    body: hasBody ? (request.body ?? undefined) : undefined,
    redirect: "manual",
    duplex: "half",
  } as RequestInit);
  try {
    return await service.fetch(forwarded);
  } catch {
    throw new FailClosed(503, "world_session_unavailable", "world session service is unavailable; failing closed");
  }
}

/** Registry rows this isolate has routed on (#29625). */
const registryRows = new RegistryRowCache();
/** Requests being retried after a stale cached row: they read fresh. */
const freshRegistryRead = new WeakSet<Request>();

/** Data-plane routes, the only ones that may route on a cached row:
 * every other branch reaches an object that does not verify a stamp. */
function registryCacheableRoute(pathname: string): boolean {
  if (pathname === "/v1/tenant" || pathname.startsWith("/v1/tenant/")) return false;
  if (pathname === "/v1/publications" || pathname.startsWith("/v1/publications/")) return false;
  if (pathname.startsWith("/v1/internal/")) return false;
  return !isWorldSessionPath(pathname) && !isGraphSessionPath(pathname);
}

/** Whether a request's body, if any, can be held for one retry: no
 * body, or a declared length within `REGISTRY_REPLAY_BODY_MAX`
 * (#30040). A body of unknown length is streamed and never held. */
function replayableBody(req: Request): boolean {
  if (req.method === "GET" || req.method === "HEAD") return true;
  const declared = req.headers.get("content-length")?.trim();
  if (declared === undefined || !/^\d+$/.test(declared)) return false;
  return Number(declared) <= REGISTRY_REPLAY_BODY_MAX;
}

async function isRegistryStale(response: Response): Promise<boolean> {
  if (response.status !== 409) return false;
  try {
    return ((await response.clone().json()) as { error?: unknown }).error === "registry_stale";
  } catch {
    return false;
  }
}

/** After a rebind commits (#29625), forget this isolate's cached row
 * and tell the binding's UserDO to verify its next request against the
 * central row, so the new ID key takes effect at once rather than
 * after the verify age. Only the jurisdiction the central tenant row
 * names is called, so no object is created anywhere else. A failure
 * here leaves the verify age as the bound; the rebind stands. */
async function dropRegistryStampAfterRebind(env: Env, response: Response): Promise<void> {
  try {
    const bindingId = ((await response.clone().json()) as { binding_id?: unknown }).binding_id;
    if (typeof bindingId !== "string") return;
    registryRows.delete(bindingId);
    const row = await new TenancyRegistry(env.TENANCY_DB).binding(bindingId);
    await dropRegistryStamp(env.USERS, bindingId, row?.tenantJurisdiction);
  } catch (e) {
    console.error("registry stamp drop failed", e instanceof Error ? e.message : String(e));
  }
}

const frontDoor = {
  async fetch(req: Request, env: Env): Promise<Response> {
    try {
      if (env.TENANT_DB_ID !== undefined) return await tenantWorkerFetch(req, env);
      const url = new URL(req.url);
      // Read-only, non-secret runtime capability diagnostics (#28660):
      // stays reachable even when FRONT_DOOR_CALLERS is unconfigured so
      // operators can distinguish unentitled tiers from outages.
      if (url.pathname === "/v1/capabilities") {
        return handleCapabilitiesRequest(req, env, {
          hasPrimaryUserNamespace: Boolean(
            env.USERS && typeof env.USERS.get === "function" && typeof env.USERS.jurisdiction === "function",
          ),
        });
      }
      if (url.pathname.startsWith("/v1/internal/bindings/")) {
        const response = await handleRebindRequest(req, env);
        if (response.status === 200) await dropRegistryStampAfterRebind(env, response);
        return response;
      }
      if (url.pathname.startsWith("/v1/internal/tenancy/")) {
        return await handleInitialBindingRequest(req, env);
      }
      if (url.pathname.startsWith("/v1/internal/migrations/")) {
        if (!migrationOperatorEnabled(env)) {
          throw new FailClosed(503, "migration_operator_disabled", "migration operator route is disabled");
        }
        if (!env.HOSTED_DIRECTORY) {
          throw new FailClosed(503, "directory_unavailable", "migration operator directory is not configured");
        }
        const directory = new PersistentHostedAccountDirectory(env.HOSTED_DIRECTORY);
        const ports = workerMigrationPorts(env.USERS, env, directory);
        return await handleMigrationOperatorRequest(req, env, ports);
      }
      // Authenticate first (#15479): the credential resolves
      // server-side to the caller's own binding and jurisdiction,
      // and those resolved values — never client headers — are the
      // routing input for everything below. The migration-operator
      // branch above is exempt: it carries its own dedicated
      // operator credential (MIGRATION_OPERATOR_TOKEN).
      const caller = authenticateFrontDoor(req, cachedFrontDoorCallersFromEnv(env.FRONT_DOOR_CALLERS));
      const bindingId = caller.bindingId;
      // #29625: the central registry read and the migration directory
      // reads are independent, so all three start together and a
      // request pays one round trip, not two. Their results are still
      // checked in the same order: the registry refusals come first.
      // A data-plane request may route on a cached row when the cache
      // is on: the UserDO verifies the forwarded stamp, and a stale
      // one is retried once below on a fresh read. A request with a
      // body qualifies only when its declared length is small enough
      // to hold for that retry (#30040); others read fresh and stream.
      const registryTtl = registryCacheTtl(env.REGISTRY_CACHE_TTL_MS);
      const registryCacheable =
        registryTtl > 0 &&
        !env.HOSTED_DIRECTORY &&
        replayableBody(req) &&
        !freshRegistryRead.has(req) &&
        registryCacheableRoute(url.pathname);
      const cachedRow = registryCacheable ? registryRows.get(bindingId, registryTtl) : null;
      const registryRead = cachedRow
        ? Promise.resolve(cachedRow.binding)
        : new TenancyRegistry(env.TENANCY_DB).binding(bindingId);
      const directoryRead = env.HOSTED_DIRECTORY
        ? (async () => {
            const directory = new PersistentHostedAccountDirectory(env.HOSTED_DIRECTORY!);
            return await Promise.all([
              directory.findRoutingMetadataByBindingId(bindingId),
              directory.findLegacyByBindingId(bindingId),
            ]);
          })()
        : null;
      // A refused request never awaits the directory read; keep its
      // failure from surfacing as an unhandled rejection.
      directoryRead?.catch(() => {});
      const binding = await registryRead;
      if (binding === null) {
        throw new FailClosed(403, "registry_binding_missing", "no central binding record exists; failing closed");
      }
      if (binding.bindingStatus !== "active") {
        throw new FailClosed(403, "registry_binding_inactive", "central binding is not active; failing closed");
      }
      if (binding.accountState !== "active") {
        throw new FailClosed(403, "registry_account_inactive", "central account is not active; failing closed");
      }
      // The central tenant row owns the active routing jurisdiction. The
      // authenticated caller's jurisdiction is a consistency check and the
      // pre-tenant-row fallback; HOSTED_DIRECTORY never chooses the route.
      if (
        binding.tenantJurisdiction !== null &&
        binding.tenantJurisdiction !== undefined &&
        binding.tenantJurisdiction !== caller.jurisdiction
      ) {
        throw new FailClosed(
          403,
          "registry_jurisdiction_mismatch",
          "authenticated caller jurisdiction differs from the central tenant registry; failing closed",
        );
      }
      const jurisdiction = binding.tenantJurisdiction ?? caller.jurisdiction;
      if (directoryRead) {
        // Central TENANCY_DB owns account/binding identity, status and the
        // active jurisdiction. HOSTED_DIRECTORY retains only operational
        // migration phase and unknown-residency legacy inventory: those
        // facts have no central equivalent yet. Its copied subject key is
        // never used to select or authorize a route.
        try {
          const [routeMetadata, legacyRecord] = await directoryRead;
          if (legacyRecord && routeMetadata) {
            throw new FailClosed(
              503,
              "invalid_directory_record",
              "binding appears in both the routing projection and legacy inventory; failing closed",
            );
          }
          if (legacyRecord) {
            throw new FailClosed(
              403,
              "legacy_subject_requires_migration",
              "legacy binding has no central account record; failing closed",
            );
          }
          if (routeMetadata?.phase === "switched") {
            return json(
              { error: "migration_switching", message: "account is switching jurisdiction; retry shortly" },
              503,
              { "retry-after": String(FENCE_RETRY_AFTER_SECONDS) },
            );
          }
          if (routeMetadata && routeMetadata.jurisdiction !== jurisdiction) {
            throw new FailClosed(
              403,
              "directory_jurisdiction_mismatch",
              "migration projection jurisdiction disagrees with the central route; failing closed",
            );
          }
        } catch (error) {
          if (error instanceof FailClosed) throw error;
          throw new FailClosed(503, "directory_unavailable", "migration route projection unavailable; failing closed");
        }
      }
      const hasBody = req.method !== "GET" && req.method !== "HEAD";
      if (hasBody) {
        // Front-door memory bound (#11337): refuse a declared
        // oversized body before anything reads it. The body is then
        // streamed, never buffered here, so the DO's capped reads
        // bound memory for chunked bodies too.
        const limit = requestBodyLimit(env.USER_CEILING_BYTES);
        const declared = req.headers.get("content-length");
        if (declared !== null) {
          if (!/^\d+$/.test(declared.trim())) {
            throw new FailClosed(400, "invalid_content_length", "content-length must be a non-negative integer");
          }
          if (Number(declared.trim()) > limit) throw bodyTooLarge(limit);
        }
      }
      // Owner-scoped tenancy routes ride the same authenticated
      // edge: the registry check above already gated them, and the
      // actor is minted from the authenticated binding below. This
      // branches before userStub so tenancy calls never touch the
      // data-plane namespace.
      if (url.pathname === "/v1/tenant" || url.pathname.startsWith("/v1/tenant/")) {
        if (!env.TENANT_OPS || typeof env.TENANT_OPS.get !== "function") {
          throw new FailClosed(
            503,
            "tenant_ops_unavailable",
            "tenancy operations namespace is not configured; failing closed",
          );
        }
        return await tenantOpsFetch(env.TENANT_OPS, bindingId, jurisdiction, req, hasBody);
      }
      // Tenant lifecycle (#15538): suspension and export-only refuse
      // here, before any data-plane object is reached, and a tenant
      // being deleted is refused outright. The lifecycle routes
      // above stay open so the state stays readable in every state.
      const lifecycleRefusal = tenantStateRefusal(binding.tenantState ?? null, req.method, url.pathname);
      if (lifecycleRefusal !== null) throw lifecycleRefusal;
      if (isGraphSessionPath(url.pathname)) {
        // Both halves of an editing session require a provisioned tenant.
        // The pre-tenant jurisdiction fallback only applies to other routes.
        if (binding.tenantState !== "active" || binding.tenantJurisdiction !== caller.jurisdiction) {
          throw new FailClosed(403, "graph_tenant_unavailable", "graph session requires an active tenant");
        }
        return await graphSessionFetch(req, env, { ...caller, jurisdiction });
      }
      if (isWorldSessionPath(url.pathname)) {
        return await worldSessionFetch(req, env, caller, jurisdiction);
      }
      // Publication routes ride the same authenticated edge: caller
      // authentication (#15479) and the registry check above
      // already gated them, and the publisher is minted from the
      // authenticated binding in publicationFetch. This branches
      // before userStub so publication calls never touch the
      // data-plane namespace.
      if (url.pathname === "/v1/publications" || url.pathname.startsWith("/v1/publications/")) {
        if (!env.PUBLIC_PLANE || typeof env.PUBLIC_PLANE.get !== "function") {
          throw new FailClosed(
            503,
            "publication_unavailable",
            "public plane namespace is not configured; failing closed",
          );
        }
        return await publicationFetch(env.PUBLIC_PLANE, bindingId, jurisdiction, req, hasBody);
      }
      const tenantDatabaseId = binding.tenantDatabaseId ?? null;
      if (binding.tenantBackend === "d1" && tenantDatabaseId === null) {
        throw new FailClosed(503, "tenant_d1_database_missing", "D1 tenant has no database id in the central registry");
      }
      if (tenantDatabaseId !== null && binding.tenantBackend !== "d1") {
        throw new FailClosed(
          503,
          "invalid_tenant_database_record",
          "central registry associates a D1 id with a non-D1 tenant",
        );
      }
      // A D1 database id selects the script identity, but does not
      // prove that its script-local UserDO contains this tenant's
      // existing state. Keep the old UserDO authoritative until the
      // platform publishes a verified activation record.
      const activation = binding.tenantWorkerActivation ?? null;
      const useTenantWorker =
        tenantDatabaseId !== null && activation !== null && activation.databaseId === tenantDatabaseId.toLowerCase();
      const stub = useTenantWorker
        ? tenantWorkerStub(env.TENANT_WORKERS, tenantDatabaseId, parseTenantWorkerLimits(env.TENANT_WORKER_LIMITS))
        : userStub(env.USERS, bindingId, jurisdiction);
      const headers = new Headers(req.headers);
      headers.delete("x-binding-id");
      headers.delete("x-jurisdiction");
      // The caller credential (#15479) is consumed at this door;
      // it is never forwarded into the user's object.
      headers.delete("authorization");
      // The bound ID key (#3818): resolved from the authenticated
      // caller record like the binding context (#15479), stripped
      // of any client-supplied copy, and re-set as an internal
      // header. Absent stays absent — the bridge routes fail
      // closed on it.
      headers.delete("x-iroh-id");
      headers.delete(HDR_IROH);
      const effectiveIrohId = binding.irohId ?? caller.irohId;
      if (effectiveIrohId !== undefined) headers.set(HDR_IROH, effectiveIrohId);
      // The binding's client-side-encryption choice (§7 of the
      // #2258 spec): resolved from the authenticated caller record
      // like the ID key (#15479) — the record is its source —
      // stripped of any client-supplied copy under either name,
      // and re-set as an internal header. Absent stays absent; the
      // DO binds its persisted default and fails closed on
      // disagreement.
      headers.delete("x-client-side-encryption");
      headers.delete(HDR_CSE);
      if (caller.clientSideEncryption !== undefined) {
        headers.set(HDR_CSE, caller.clientSideEncryption ? "1" : "0");
      }
      // The migration principal (#3404) is set only by the migration
      // coordinator on its own stub calls, never through this door.
      headers.delete(HDR_MIGRATION);
      // The blob holder principal (#29536) is set only by the worker's
      // own holder calls, never through this door.
      headers.delete(HDR_BLOB_HOLDER);
      // So is the meter rollup principal (#23109).
      headers.delete(HDR_METER_ROLLUP);
      headers.set(HDR_BINDING, bindingId);
      headers.set(HDR_JURISDICTION, jurisdiction);
      headers.set(HDR_ROUTED, "restricted");
      headers.delete(HDR_TENANT_DATABASE_ID);
      if (useTenantWorker) headers.set(HDR_TENANT_DATABASE_ID, tenantDatabaseId);
      // #29625: the stamp of the registry row this route was chosen
      // from, for the UserDO to verify. A tenant Worker's UserDO reads
      // its stamp from TenantOpsDO (#30203); its row is cached only
      // once its script has answered that it verified one, so a
      // script uploaded before that never serves a cached route.
      headers.delete(HDR_REGISTRY_STAMP);
      headers.delete(HDR_REGISTRY_DROP);
      headers.delete(HDR_REGISTRY_CACHED);
      const stamp = cachedRow?.stamp ?? (await registryStamp(binding));
      headers.set(HDR_REGISTRY_STAMP, stamp);
      if (cachedRow) headers.set(HDR_REGISTRY_CACHED, "1");
      if (registryCacheable && !cachedRow && !useTenantWorker) registryRows.set(bindingId, binding, stamp);
      // #30040: a body routed on a cached row is held, so the retry on
      // a stale row can send it again. Its declared length bounds it.
      const heldBody = cachedRow && hasBody ? await req.arrayBuffer() : null;
      const forwarded = new Request(req.url, {
        method: req.method,
        headers,
        body: heldBody ?? (hasBody ? (req.body ?? undefined) : undefined),
        duplex: "half",
      } as RequestInit);
      let response: Response;
      try {
        response = await stub.fetch(forwarded);
      } catch (e) {
        if (!useTenantWorker) throw e;
        // #30975: a tenant script that threw, including one stopped
        // by its CPU or subrequest limit, is answered by name.
        console.error("tenant worker failed", e instanceof Error ? e.message : String(e));
        return json(
          { error: "tenant_worker_failed", message: "the tenant's Worker could not answer this request" },
          503,
          { "retry-after": String(TENANT_WORKER_RETRY_AFTER_SECONDS) },
        );
      }
      if (useTenantWorker && registryCacheable && !cachedRow && response.headers.get(HDR_REGISTRY_VERIFIED) === "1") {
        registryRows.set(bindingId, binding, stamp);
      }
      if (cachedRow && (await isRegistryStale(response))) {
        // The cached row is stale: forget it and route once more on a
        // fresh read. A retry that is refused again is answered as is.
        registryRows.delete(bindingId);
        const retry =
          heldBody === null ? req : new Request(req.url, { method: req.method, headers: req.headers, body: heldBody });
        freshRegistryRead.add(retry);
        return await frontDoor.fetch(retry, env);
      }
      return response;
    } catch (e) {
      if (e instanceof FailClosed) return json({ error: e.code, message: e.message }, e.status);
      throw e;
    }
  },

  /** GC sweep schedule (#12807, design section 6): on each cron
   * tick, drive one sweep epoch on every supported jurisdiction's
   * public plane. The sweep itself — consume, mark, sweep, and the
   * CDN epoch advance that paces invalidation — runs inside
   * PublicPlaneDO; this handler only constructs the internal stub
   * calls, the one place the sweep header is ever set. An
   * unconfigured public plane skips the tick; a configured plane
   * whose sweep fails fails the invocation loudly. */
  async scheduled(event: { cron: string }, env: Env): Promise<void> {
    // #29536: one bounded step of the plaintext blob holder backfill
    // and sweeps. Its failures are its own and never stop the
    // publication sweep below.
    const holders = holderTick(env as unknown as HolderDriverEnv, (bindingId, jurisdiction) =>
      userStub(env.USERS, bindingId, jurisdiction),
    ).catch((e: unknown) => {
      console.error("blob holder tick failed", e instanceof Error ? e.message : String(e));
    });
    // #23109: one page of today's content-free metering rollup.
    const meters = meterTick(env as unknown as MeterDriverEnv, (bindingId, jurisdiction) =>
      userStub(env.USERS, bindingId, jurisdiction),
    ).catch((e: unknown) => {
      console.error("meter rollup tick failed", e instanceof Error ? e.message : String(e));
    });
    const background = Promise.all([holders, meters]);
    // The holder and meter steps run on every trigger (hourly, so a
    // pass reaches 4,800 bindings a day); the publication sweep keeps
    // its own six-hourly trigger.
    if (event.cron === BACKGROUND_CRON) {
      await background;
      return;
    }
    if (!env.PUBLIC_PLANE || typeof env.PUBLIC_PLANE.get !== "function") {
      await background;
      return;
    }
    await Promise.all(
      SUPPORTED_JURISDICTIONS.map(async (jurisdiction) => {
        const stub = publicPlaneStub(env.PUBLIC_PLANE!, jurisdiction);
        const res = await stub.fetch(
          new Request("https://hosted.internal/v1/internal/publications/gc-sweep", {
            method: "POST",
            headers: { "content-type": "application/json", [HDR_PUBLICATION_SWEEP]: "1" },
            body: "{}",
          }),
        );
        if (!res.ok) {
          throw new FailClosed(503, "gc_sweep_failed", `GC sweep for ${jurisdiction} failed with status ${res.status}`);
        }
      }),
    ).finally(() => background);
  },
};

export default frontDoor;
