/**
 * Control-record producer feed (#20619): the producer half of the
 * #10154 cache contract.
 *
 * `cache_contract.ts` pins the decision core (`applyEvent`,
 * `decideCache`, `stampFor`), but before this module nothing in the
 * Worker could produce the contract's inputs: no control record was
 * ever pushed to a `QueryCache` DO, no policy epoch had a source, and
 * the `WatermarkCoordinator`'s kept watermark was observed post-answer
 * and never delivered to the per-query DO.
 *
 * This module is the pure producer core: strict validation of pushed
 * events (a malformed push is refused, never applied), the empty
 * record a DO starts from, and the forwarder event builders that keep
 * the event sequence consecutive and the lease renewed. The durable
 * shell is `cache_do.ts` (POST /control, GET /control); the search
 * path's best-effort watermark forwarding lives in `search.ts`.
 *
 * Epoch source (#20619 scope choice): the Worker-held control record
 * itself, fed by policy events pushed on the same /control route —
 * a revocation is a `policy` event raising the epoch, and the DO
 * records exactly what `applyEvent` applies. There is no lookup per
 * hit and no permissive default: a record that never received a
 * policy event keeps `policyEpoch: null`, which the contract treats
 * as unknown, and unknown never serves (#10166 owns serve-gating).
 */
import { applyEvent, type ControlEvent, type ControlRecord } from "./cache_contract";

/** Lease length the forwarder grants on each push (ms). */
export const CONTROL_LEASE_MS = 60_000;

/** The record a DO holds before any event is pushed. */
export function emptyControlRecord(): ControlRecord {
  return { sequence: 0, gap: false, watermark: null, policyEpoch: null, leaseUntil: 0 };
}

function isNonNegativeSafeInt(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function isPositiveSafeInt(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 1;
}

/**
 * Validate one pushed event. Returns null for anything malformed:
 * unknown kind, a non-positive or non-integer sequence, or a payload
 * value that is not a non-negative safe integer. Callers refuse null
 * before anything is stored (fail closed, same style as cache_do's
 * /query body checks).
 */
export function parseControlEvent(value: unknown): ControlEvent | null {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return null;
  const e = value as Record<string, unknown>;
  if (!isPositiveSafeInt(e.sequence)) return null;
  switch (e.kind) {
    case "watermark":
      return isNonNegativeSafeInt(e.watermark) ? { kind: "watermark", sequence: e.sequence, watermark: e.watermark } : null;
    case "policy":
      return isNonNegativeSafeInt(e.epoch) ? { kind: "policy", sequence: e.sequence, epoch: e.epoch } : null;
    case "lease":
      return isNonNegativeSafeInt(e.until) ? { kind: "lease", sequence: e.sequence, until: e.until } : null;
    default:
      return null;
  }
}

/**
 * Validate a resync payload (the recovery path for a gapped record):
 * all four fields must be present and well-formed, otherwise null.
 */
export function parseResyncRecord(value: unknown): ControlRecord | null {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return null;
  const r = value as Record<string, unknown>;
  if (!isNonNegativeSafeInt(r.sequence)) return null;
  if (!isNonNegativeSafeInt(r.watermark)) return null;
  if (!isNonNegativeSafeInt(r.policyEpoch)) return null;
  if (!isNonNegativeSafeInt(r.leaseUntil)) return null;
  return { sequence: r.sequence, gap: false, watermark: r.watermark, policyEpoch: r.policyEpoch, leaseUntil: r.leaseUntil };
}

/**
 * The events a watermark forwarder pushes for one observed watermark:
 * the watermark itself, then a lease renewal, at consecutive
 * sequences after `record.sequence`. A gapped record gets no events —
 * it stays failed closed until a resync, per the contract.
 */
export function watermarkPushEvents(record: ControlRecord, watermark: number, now: number, leaseMs: number = CONTROL_LEASE_MS): ControlEvent[] {
  if (record.gap) return [];
  if (!isNonNegativeSafeInt(watermark)) return [];
  return [
    { kind: "watermark", sequence: record.sequence + 1, watermark },
    { kind: "lease", sequence: record.sequence + 2, until: now + leaseMs },
  ];
}

/** The events a policy authority push produces: epoch, then lease renewal. */
export function policyPushEvents(record: ControlRecord, epoch: number, now: number, leaseMs: number = CONTROL_LEASE_MS): ControlEvent[] {
  if (record.gap) return [];
  if (!isNonNegativeSafeInt(epoch)) return [];
  return [
    { kind: "policy", sequence: record.sequence + 1, epoch },
    { kind: "lease", sequence: record.sequence + 2, until: now + leaseMs },
  ];
}

/** Apply a validated event list in order (the DO persists the result). */
export function applyEvents(record: ControlRecord, events: readonly ControlEvent[]): ControlRecord {
  return events.reduce<ControlRecord>((r, e) => applyEvent(r, e), record);
}

interface ControlStub {
  fetch: (url: string, init?: RequestInit) => Promise<Response>;
}

interface ControlNamespace {
  idFromName: (name: string) => unknown;
  get: (id: unknown) => ControlStub;
}

async function readControlRecord(stub: ControlStub): Promise<ControlRecord | null> {
  const resp = await stub.fetch("https://do/control");
  if (!resp.ok) return null;
  const body = (await resp.json()) as { record?: ControlRecord | null };
  return body.record ?? null;
}

/**
 * Deliver the coordinator's current watermark to one QueryCache DO
 * as pushed events (sequence + lease maintained here). Best-effort,
 * like `observeCorpusWatermark`: forwarding never fails a search.
 * Returns the record after the push, or null when there was nothing
 * deliverable (no record yet is fine — the push creates it; a gapped
 * record is left failed closed for a resync).
 */
export async function forwardWatermarkToQueryCache(
  cache: DurableObjectNamespace,
  key: string,
  watermark: number,
  now: number = Date.now(),
): Promise<ControlRecord | null> {
  try {
    const ns = cache as unknown as ControlNamespace;
    const stub = ns.get(ns.idFromName(key));
    const current = (await readControlRecord(stub)) ?? emptyControlRecord();
    const events = watermarkPushEvents(current, watermark, now);
    if (events.length === 0) return current;
    let record: ControlRecord | null = null;
    for (const event of events) {
      const resp = await stub.fetch("https://do/control", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ event }),
      });
      if (!resp.ok) return null;
      record = ((await resp.json()) as { record: ControlRecord }).record;
    }
    return record;
  } catch {
    return null;
  }
}
