// Signed binding-service rebind route (#15480).
// The service signature and new-key countersignature are the caller
// credentials; the pinned public key is configured by the Worker operator.

import { TenancyRegistry, type SignedRebindRecord, type TenancyDatabase } from "./tenancy-registry.ts";
import { FailClosed } from "./routing.ts";
import { hexToBytes } from "./ed25519.ts";

const PATH = "/v1/internal/bindings/rebind";
const PREFIX = "/v1/internal/bindings/";
const MAX_BODY_BYTES = 4096;
const MAX_SERVICE_KEY_CACHE_ENTRIES = 16;
const SERVICE_KEY_HEX_RE = /^[0-9a-f]{64}$/;
const UTF8_DECODER = new TextDecoder("utf-8", { fatal: true });
const RECORD_KEYS = [
  "rebind_id",
  "binding_id",
  "old_iroh_id",
  "new_iroh_id",
  "effective_at",
  "via",
  "service_signature",
  "new_key_countersignature",
] as const;
const RECORD_KEY_SET = new Set<string>(RECORD_KEYS);

const serviceKeyCache = new Map<string, Uint8Array>();

export interface RebindRouteStats {
  requestsTotal: number;
  keyCacheHits: number;
  keyCacheMisses: number;
  keyCacheSize: number;
  unconfiguredRejections: number;
  invalidBodyRejections: number;
  bodyTooLargeRejections: number;
  reboundsApplied: number;
}

const routeStats = {
  requestsTotal: 0,
  keyCacheHits: 0,
  keyCacheMisses: 0,
  unconfiguredRejections: 0,
  invalidBodyRejections: 0,
  bodyTooLargeRejections: 0,
  reboundsApplied: 0,
};

/** Return a snapshot of isolate-local rebind route telemetry counters. */
export function getRebindRouteStats(): RebindRouteStats {
  return {
    requestsTotal: routeStats.requestsTotal,
    keyCacheHits: routeStats.keyCacheHits,
    keyCacheMisses: routeStats.keyCacheMisses,
    keyCacheSize: serviceKeyCache.size,
    unconfiguredRejections: routeStats.unconfiguredRejections,
    invalidBodyRejections: routeStats.invalidBodyRejections,
    bodyTooLargeRejections: routeStats.bodyTooLargeRejections,
    reboundsApplied: routeStats.reboundsApplied,
  };
}

/** Reset isolate-local rebind route stats and decoded verifying-key cache (intended for tests). */
export function resetRebindRouteStats(): void {
  routeStats.requestsTotal = 0;
  routeStats.keyCacheHits = 0;
  routeStats.keyCacheMisses = 0;
  routeStats.unconfiguredRejections = 0;
  routeStats.invalidBodyRejections = 0;
  routeStats.bodyTooLargeRejections = 0;
  routeStats.reboundsApplied = 0;
  serviceKeyCache.clear();
}

function resolveServiceKeyBytes(serviceKeyHex: string): Uint8Array {
  const cached = serviceKeyCache.get(serviceKeyHex);
  if (cached !== undefined) {
    routeStats.keyCacheHits++;
    return cached.slice();
  }
  routeStats.keyCacheMisses++;
  const decoded = hexToBytes(serviceKeyHex);
  if (serviceKeyCache.size >= MAX_SERVICE_KEY_CACHE_ENTRIES) {
    const oldestKey = serviceKeyCache.keys().next().value;
    if (oldestKey !== undefined) serviceKeyCache.delete(oldestKey);
  }
  serviceKeyCache.set(serviceKeyHex, decoded);
  return decoded.slice();
}

export interface RebindRouteEnv {
  TENANCY_DB?: TenancyDatabase;
  /** Raw Ed25519 verifying key in 64-character lowercase hexadecimal. */
  REBIND_SERVICE_PUBLIC_KEY?: string;
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

async function bodyObject(req: Request): Promise<Record<string, unknown>> {
  const declared = req.headers.get("content-length");
  if (declared !== null && (!/^\d+$/.test(declared) || Number(declared) > MAX_BODY_BYTES)) {
    routeStats.bodyTooLargeRejections++;
    throw new FailClosed(413, "body_too_large", "rebind request body exceeds 4096 bytes");
  }
  const reader = req.body?.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  if (reader) {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > MAX_BODY_BYTES) {
        await reader.cancel();
        routeStats.bodyTooLargeRejections++;
        throw new FailClosed(413, "body_too_large", "rebind request body exceeds 4096 bytes");
      }
      chunks.push(value);
    }
  }
  let bytes: Uint8Array;
  if (chunks.length === 1) {
    bytes = chunks[0]!;
  } else {
    bytes = new Uint8Array(size);
    let offset = 0;
    for (const chunk of chunks) {
      bytes.set(chunk, offset);
      offset += chunk.byteLength;
    }
  }
  let value: unknown;
  try {
    value = JSON.parse(UTF8_DECODER.decode(bytes));
  } catch {
    routeStats.invalidBodyRejections++;
    throw new FailClosed(400, "invalid_body", "rebind request body must be JSON");
  }
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    routeStats.invalidBodyRejections++;
    throw new FailClosed(400, "invalid_body", "rebind request body must be a JSON object");
  }
  return value as Record<string, unknown>;
}

function exactRecord(body: Record<string, unknown>): SignedRebindRecord {
  const keys = Object.keys(body);
  if (keys.length !== RECORD_KEYS.length || keys.some((key) => !RECORD_KEY_SET.has(key))) {
    routeStats.invalidBodyRejections++;
    throw new FailClosed(400, "invalid_rebind_record", "request must contain exactly the Rust RebindRecord fields");
  }
  const fields = RECORD_KEYS.map((key) => body[key]);
  if (fields.some((value) => typeof value !== "string")) {
    routeStats.invalidBodyRejections++;
    throw new FailClosed(400, "invalid_rebind_record", "all Rust RebindRecord fields must be strings");
  }
  return {
    rebindId: body.rebind_id as string,
    bindingId: body.binding_id as string,
    oldIrohId: body.old_iroh_id as string,
    newIrohId: body.new_iroh_id as string,
    effectiveAt: body.effective_at as string,
    via: body.via as SignedRebindRecord["via"],
    serviceSignature: body.service_signature as string,
    newKeyCountersignature: body.new_key_countersignature as string,
  };
}

/** Handle the cryptographically authenticated rebind write from the binding service.
 * Unknown paths under the reserved prefix fail closed instead of reaching a user DO. */
export async function handleRebindRequest(req: Request, env: RebindRouteEnv): Promise<Response> {
  try {
    const url = new URL(req.url);
    if (!url.pathname.startsWith(PREFIX)) return json({ error: "not_found" }, 404);
    routeStats.requestsTotal++;
    if (url.pathname !== PATH) throw new FailClosed(404, "not_found", "no such binding control route");
    if (req.method !== "POST") throw new FailClosed(405, "method_not_allowed", "binding control route requires POST");
    if ((req.headers.get("content-type") ?? "").split(";")[0]?.trim().toLowerCase() !== "application/json") {
      throw new FailClosed(415, "content_type_required", "binding control route requires application/json");
    }
    const serviceKeyHex = env.REBIND_SERVICE_PUBLIC_KEY;
    if (typeof serviceKeyHex !== "string" || !SERVICE_KEY_HEX_RE.test(serviceKeyHex)) {
      routeStats.unconfiguredRejections++;
      throw new FailClosed(503, "rebind_service_unconfigured", "a trusted binding-service public key is required");
    }
    const record = exactRecord(await bodyObject(req));
    const result = await new TenancyRegistry(env.TENANCY_DB).applyRebind(record, resolveServiceKeyBytes(serviceKeyHex));
    routeStats.reboundsApplied++;
    return json({
      result: "rebound",
      binding_id: result.bindingId,
      iroh_id: result.irohId,
      status: result.bindingStatus,
    });
  } catch (error) {
    if (error instanceof FailClosed) return json({ error: error.code, message: error.message }, error.status);
    throw error;
  }
}
