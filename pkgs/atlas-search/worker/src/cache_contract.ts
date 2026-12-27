/**
 * Cache epoch and hot-result contract (#10154; design part C, "#9134
 * tenant hot cache", statements S2.4–S2.6 and S2.17).
 *
 * The current #9092 result cache is indefinite. This module is the pure
 * decision core for the bounded replacement: it never reads a clock or
 * the network, so the caller supplies `now` and the control record.
 *
 * The control plane (a Durable Object per tenant) durably records four
 * things pushed to it, never looked up per hit:
 *
 *   - the corpus watermark, a monotonic sequence ingestion pushes when
 *     the tenant's corpus changes (#9092's publisher, consumed here only
 *     as an event shape);
 *   - the policy epoch, a monotonic authorization epoch the policy
 *     authority pushes, raised on every revocation (#9083 owns it);
 *   - the event sequence, so a lost event is detected as a gap;
 *   - a lease, renewed while the push channel is known to be live.
 *
 * Serving rules (fail closed):
 *
 *   1. Real-time and cache-disable requests always bypass the result
 *      cache, and nothing they read is admitted to it.
 *   2. With no control record, an event gap, an expired lease, or an
 *      unknown policy epoch, nothing is served from cache.
 *   3. An entry stored under an older policy epoch never serves:
 *      revocation is immediate. A request authorized at another epoch
 *      than the control record's is not served from cache either.
 *   4. An entry serves only while the corpus watermark has advanced at
 *      most `maxWatermarkLag` steps past the watermark it was filled at.
 *   5. A fresh hit serves without any source (Turso) lookup.
 *
 * The cache key binds tenant, authorization scope, policy epoch,
 * normalized query, schema version and search-space version, so a
 * change to any of them is a different entry.
 */

/** Deployment configuration with safe defaults. */
export interface CacheContractConfig {
  /** Watermark steps an entry may lag the current corpus (0 = exact). */
  readonly maxWatermarkLag: number;
}

export const DEFAULT_CACHE_CONTRACT_CONFIG: CacheContractConfig = {
  maxWatermarkLag: 0,
};

/** Upper bound accepted for `maxWatermarkLag`; larger values clamp. */
export const MAX_WATERMARK_LAG_CAP = 64;

/** Clamp a partial config to the safe range. */
export function resolveCacheContractConfig(
  partial: Partial<CacheContractConfig> = {},
): CacheContractConfig {
  const lag = partial.maxWatermarkLag ?? DEFAULT_CACHE_CONTRACT_CONFIG.maxWatermarkLag;
  const safe = Number.isInteger(lag) && lag >= 0 ? Math.min(lag, MAX_WATERMARK_LAG_CAP) : 0;
  return { maxWatermarkLag: safe };
}

/** The durable control record for one tenant. */
export interface ControlRecord {
  /** Last applied event sequence. */
  readonly sequence: number;
  /** Set once a sequence gap is seen; cleared only by a resync. */
  readonly gap: boolean;
  /** Current corpus watermark, or null before the first push. */
  readonly watermark: number | null;
  /** Current policy epoch, or null when unknown. */
  readonly policyEpoch: number | null;
  /** Lease expiry (ms since epoch); serving requires `now < leaseUntil`. */
  readonly leaseUntil: number;
}

/** An event pushed to the control plane. */
export type ControlEvent =
  | { readonly kind: "watermark"; readonly sequence: number; readonly watermark: number }
  | { readonly kind: "policy"; readonly sequence: number; readonly epoch: number }
  | { readonly kind: "lease"; readonly sequence: number; readonly until: number };

/** A fresh record after a resync from the authorities. */
export function resyncedRecord(
  sequence: number,
  watermark: number,
  policyEpoch: number,
  leaseUntil: number,
): ControlRecord {
  return { sequence, gap: false, watermark, policyEpoch, leaseUntil };
}

/**
 * Apply one pushed event. Sequences must be consecutive: a skipped
 * sequence sets `gap` and the record stays failed closed until a resync.
 * A duplicate or older sequence is ignored (at-least-once delivery).
 * Watermark and policy epoch only move forward.
 */
export function applyEvent(record: ControlRecord, event: ControlEvent): ControlRecord {
  if (event.sequence <= record.sequence) return record;
  if (record.gap || event.sequence !== record.sequence + 1) {
    return { ...record, sequence: Math.max(record.sequence, event.sequence), gap: true };
  }
  const next = { ...record, sequence: event.sequence };
  switch (event.kind) {
    case "watermark":
      return { ...next, watermark: Math.max(record.watermark ?? event.watermark, event.watermark) };
    case "policy":
      return { ...next, policyEpoch: Math.max(record.policyEpoch ?? event.epoch, event.epoch) };
    case "lease":
      return { ...next, leaseUntil: Math.max(record.leaseUntil, event.until) };
  }
}

/** The parts the cache key binds. */
export interface CacheKeyParts {
  readonly tenant: string;
  readonly authzScope: string;
  readonly policyEpoch: number;
  readonly normalizedQuery: string;
  readonly schemaVersion: string;
  readonly searchSpaceVersion: string;
}

/**
 * The cache key. Each part is length-prefixed so no two different part
 * tuples can produce the same key.
 */
export function cacheKey(parts: CacheKeyParts): string {
  const fields = [
    parts.tenant,
    parts.authzScope,
    String(parts.policyEpoch),
    parts.normalizedQuery,
    parts.schemaVersion,
    parts.searchSpaceVersion,
  ];
  return `hc1|${fields.map((f) => `${f.length}:${f}`).join("|")}`;
}

/** A stored hot result's stamp. */
export interface CachedStamp {
  readonly policyEpoch: number;
  readonly watermark: number;
}

/** Public request flags. */
export interface RequestFlags {
  readonly realtime?: boolean;
  readonly cacheDisabled?: boolean;
}

/** One read request, already authorized at `authorizedEpoch`. */
export interface CacheRequest {
  readonly flags: RequestFlags;
  /** The policy epoch the tenant authorization check ran at. */
  readonly authorizedEpoch: number;
}

export type BypassReason =
  | "realtime"
  | "cache_disabled"
  | "no_control_record"
  | "event_gap"
  | "lease_expired"
  | "policy_epoch_unknown"
  | "policy_epoch_mismatch"
  | "policy_epoch_stale"
  | "watermark_unknown"
  | "watermark_lag"
  | "miss";

export type CacheDecision =
  | { readonly action: "serve" }
  | { readonly action: "bypass"; readonly reason: BypassReason; readonly admit: boolean };

/**
 * Decide whether a hot result may serve. `stamp` is the stored entry's
 * stamp, or null on a miss. `admit` says whether a source read made
 * under this decision may be stored back into the cache.
 */
export function decideCache(
  request: CacheRequest,
  record: ControlRecord | null,
  stamp: CachedStamp | null,
  now: number,
  config: CacheContractConfig = DEFAULT_CACHE_CONTRACT_CONFIG,
): CacheDecision {
  const closed = (reason: BypassReason): CacheDecision => ({ action: "bypass", reason, admit: false });
  if (request.flags.realtime === true) return closed("realtime");
  if (request.flags.cacheDisabled === true) return closed("cache_disabled");
  if (record === null) return closed("no_control_record");
  if (record.gap) return closed("event_gap");
  if (!(now < record.leaseUntil)) return closed("lease_expired");
  if (record.policyEpoch === null) return closed("policy_epoch_unknown");
  if (request.authorizedEpoch !== record.policyEpoch) return closed("policy_epoch_mismatch");
  if (record.watermark === null) return closed("watermark_unknown");
  if (stamp === null) return { action: "bypass", reason: "miss", admit: true };
  if (stamp.policyEpoch !== record.policyEpoch) {
    return { action: "bypass", reason: "policy_epoch_stale", admit: true };
  }
  if (record.watermark - stamp.watermark > config.maxWatermarkLag) {
    return { action: "bypass", reason: "watermark_lag", admit: true };
  }
  return { action: "serve" };
}

/** The stamp to store with a result read from source under `record`. */
export function stampFor(record: ControlRecord): CachedStamp | null {
  if (record.policyEpoch === null || record.watermark === null || record.gap) return null;
  return { policyEpoch: record.policyEpoch, watermark: record.watermark };
}

/** What a read-through produced. */
export interface ReadThrough<T> {
  readonly value: T;
  readonly decision: CacheDecision;
  /** The stamp to store, or null when the result must not be cached. */
  readonly store: CachedStamp | null;
}

/**
 * Serve from cache or read the source. `cached` is called only on a
 * serve and `source` only on a bypass, so a fresh hit makes no source
 * lookup.
 */
export async function readThrough<T>(
  request: CacheRequest,
  record: ControlRecord | null,
  stamp: CachedStamp | null,
  now: number,
  cached: () => T,
  source: () => Promise<T>,
  config: CacheContractConfig = DEFAULT_CACHE_CONTRACT_CONFIG,
): Promise<ReadThrough<T>> {
  const decision = decideCache(request, record, stamp, now, config);
  if (decision.action === "serve") return { value: cached(), decision, store: null };
  const value = await source();
  const store = decision.admit && record !== null ? stampFor(record) : null;
  return { value, decision, store };
}
