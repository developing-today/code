/**
 * Control-record producer core for the bounded QueryCache (#20619;
 * consumer: #10166, contract: #10154 in cache_contract.ts).
 *
 * The contract's decision core (`decideCache`) needs a durable
 * control record — corpus watermark, policy epoch, event sequence,
 * lease — but before this module nothing in the Worker produced
 * one: no epoch source, no tenant threading, and no delivery of the
 * WatermarkCoordinator's value to the per-query Durable Object.
 *
 * This module is the producer's pure core: the empty record a DO
 * starts from, strict parsing of pushed events and of the
 * tenant/epoch threading a request carries, and the forwarder that
 * turns an observed corpus watermark into the watermark+lease event
 * pair the DO applies via `cache_contract.applyEvent`. Serving
 * decisions stay with #10166: this module never serves, it only
 * produces and delivers records, and every absent or malformed
 * input resolves to "no authorization" — never a permissive default.
 */
import { applyEvent, type ControlEvent, type ControlRecord } from "./cache_contract";

/** Lease a forwarding pass grants the record it pushes (ms). */
export const CONTROL_LEASE_MS = 5 * 60_000;

/** The record before any event: sequence 0, everything unknown. */
export function initialControlRecord(): ControlRecord {
  return { sequence: 0, gap: false, watermark: null, policyEpoch: null, leaseUntil: 0 };
}

function isNonNegativeSafeInteger(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

/**
 * Parse one pushed control event from an untrusted body. Returns
 * null for anything that is not exactly a watermark, policy, or
 * lease event with a positive safe-integer sequence and a
 * non-negative safe-integer payload — a malformed push is refused,
 * never coerced into a record change.
 */
export function parseControlEvent(value: unknown): ControlEvent | null {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return null;
  const event = value as Record<string, unknown>;
  if (!isNonNegativeSafeInteger(event.sequence) || event.sequence < 1) return null;
  const sequence = event.sequence;
  switch (event.kind) {
    case "watermark":
      return isNonNegativeSafeInteger(event.watermark)
        ? { kind: "watermark", sequence, watermark: event.watermark }
        : null;
    case "policy":
      return isNonNegativeSafeInteger(event.epoch) ? { kind: "policy", sequence, epoch: event.epoch } : null;
    case "lease":
      return isNonNegativeSafeInteger(event.until) ? { kind: "lease", sequence, until: event.until } : null;
    default:
      return null;
  }
}

/** The tenant/epoch threading a cache-authorized request carries. */
export interface CacheAuthorization {
  readonly tenant: string;
  readonly authorizedEpoch: number;
}

/**
 * Resolve the threading inputs into a cache authorization. Both a
 * non-empty tenant string and a non-negative safe-integer epoch are
 * required; absent or malformed either one yields null, which every
 * caller must treat as unauthorized-for-cache (fail closed).
 */
export function resolveCacheAuthorization(input: {
  tenant?: unknown;
  authorizedEpoch?: unknown;
}): CacheAuthorization | null {
  if (typeof input.tenant !== "string" || input.tenant.length === 0) return null;
  if (!isNonNegativeSafeInteger(input.authorizedEpoch)) return null;
  return { tenant: input.tenant, authorizedEpoch: input.authorizedEpoch };
}

/** The slice of a QueryCache stub the forwarder needs. */
export interface ControlRecordSink {
  fetch: (
    input: string,
    init?: { method?: string; headers?: Record<string, string>; body?: string },
  ) => Promise<Response>;
}

/**
 * Forward one observed corpus watermark into a QueryCache DO's
 * control record. The DO's current sequence is read first, then a
 * watermark event and a lease renewal are pushed at the next two
 * sequences, so the pair applies via `applyEvent` with no gap as
 * long as pushes to one DO are serialized (the DO's fetch handler
 * is single-threaded; a concurrent push that lands between the read
 * and the write is detected by the DO as a sequence gap and fails
 * closed until a resync, per the contract). Best-effort like
 * watermark observation itself: any failure returns false and never
 * fails the search that observed the watermark.
 *
 * With `policyEpoch` (#10166), a policy event carrying the epoch the
 * forwarding request was authorized at rides between the watermark
 * and the lease. The epoch is the authority's answer at the Worker's
 * own authorization check, and the record's epoch only moves forward,
 * so a request authorized after a revocation raises it and every
 * entry stamped under the older epoch stops serving.
 */
export async function forwardWatermarkToQueryCache(
  sink: ControlRecordSink,
  watermark: number,
  now: number = Date.now(),
  leaseMs: number = CONTROL_LEASE_MS,
  policyEpoch?: number,
): Promise<boolean> {
  if (!isNonNegativeSafeInteger(watermark)) return false;
  if (policyEpoch !== undefined && !isNonNegativeSafeInteger(policyEpoch)) return false;
  try {
    const currentResp = await sink.fetch("https://do/control", { method: "GET" });
    if (!currentResp.ok) return false;
    const current = (await currentResp.json()) as { record?: ControlRecord | null };
    const record = current.record ?? initialControlRecord();
    const events: ControlEvent[] = [{ kind: "watermark", sequence: record.sequence + 1, watermark }];
    if (policyEpoch !== undefined) {
      events.push({ kind: "policy", sequence: record.sequence + 2, epoch: policyEpoch });
    }
    events.push({ kind: "lease", sequence: record.sequence + events.length + 1, until: now + leaseMs });
    for (const event of events) {
      const resp = await sink.fetch("https://do/control", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ event }),
      });
      if (!resp.ok) return false;
    }
    return true;
  } catch {
    return false;
  }
}

/** Apply a parsed event to a stored record (re-exported seam for the DO). */
export function applyControlEvent(record: ControlRecord, event: ControlEvent): ControlRecord {
  return applyEvent(record, event);
}
