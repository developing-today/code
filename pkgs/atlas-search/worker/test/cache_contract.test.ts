import { describe, expect, it } from "vitest";
import {
  DEFAULT_CACHE_CONTRACT_CONFIG,
  MAX_WATERMARK_LAG_CAP,
  applyEvent,
  cacheKey,
  decideCache,
  readThrough,
  resolveCacheContractConfig,
  resyncedRecord,
  stampFor,
  type CacheKeyParts,
  type CachedStamp,
  type ControlEvent,
  type ControlRecord,
  type ReadThrough,
} from "../src/cache_contract";

// Oracle: design part C "#9134 tenant hot cache" (S2.4–S2.6, S2.17),
// issue #10154. Policy epoch stale or unknown never serves; a fresh hot
// result serves without a source lookup; real-time and disable flags
// bypass the cache. The generated-trace test below checks the module
// against this file's own state model, written from the design text and
// not from the module.

const T0 = 1_700_000_000_000;
const LEASE = 30_000;

function live(over: Partial<ControlRecord> = {}): ControlRecord {
  return { ...resyncedRecord(10, 5, 3, T0 + LEASE), ...over };
}

const AUTHORIZED = { flags: {}, authorizedEpoch: 3 };
const FRESH: CachedStamp = { policyEpoch: 3, watermark: 5 };

describe("serving rules", () => {
  it("serves a fresh hit", () => {
    expect(decideCache(AUTHORIZED, live(), FRESH, T0)).toEqual({ action: "serve" });
  });

  it("real-time and cache-disable bypass and are never admitted", () => {
    for (const flags of [{ realtime: true }, { cacheDisabled: true }, { realtime: true, cacheDisabled: true }]) {
      const d = decideCache({ ...AUTHORIZED, flags }, live(), FRESH, T0);
      expect(d.action).toBe("bypass");
      expect(d.action === "bypass" && d.admit).toBe(false);
    }
  });

  it("fails closed without a usable control record", () => {
    const cases: [ControlRecord | null, string][] = [
      [null, "no_control_record"],
      [live({ gap: true }), "event_gap"],
      [live({ leaseUntil: T0 }), "lease_expired"],
      [live({ policyEpoch: null }), "policy_epoch_unknown"],
      [live({ watermark: null }), "watermark_unknown"],
    ];
    for (const [record, reason] of cases) {
      expect(decideCache(AUTHORIZED, record, FRESH, T0)).toEqual({ action: "bypass", reason, admit: false });
    }
  });

  it("a stale policy epoch never serves, and revocation is immediate", () => {
    const revoked = live({ policyEpoch: 4 });
    expect(decideCache({ flags: {}, authorizedEpoch: 4 }, revoked, FRESH, T0)).toMatchObject({
      action: "bypass",
      reason: "policy_epoch_stale",
    });
    // Authorization ran at a newer epoch than the record has heard of.
    expect(decideCache({ flags: {}, authorizedEpoch: 4 }, live(), FRESH, T0)).toMatchObject({
      action: "bypass",
      reason: "policy_epoch_mismatch",
      admit: false,
    });
  });

  it("watermark lag is bounded by config", () => {
    const ahead = live({ watermark: 7 });
    expect(decideCache(AUTHORIZED, ahead, FRESH, T0).action).toBe("bypass");
    const lax = resolveCacheContractConfig({ maxWatermarkLag: 2 });
    expect(decideCache(AUTHORIZED, ahead, FRESH, T0, lax).action).toBe("serve");
    expect(decideCache(AUTHORIZED, live({ watermark: 8 }), FRESH, T0, lax).action).toBe("bypass");
  });

  it("config clamps to the safe range", () => {
    expect(resolveCacheContractConfig()).toEqual(DEFAULT_CACHE_CONTRACT_CONFIG);
    expect(resolveCacheContractConfig({ maxWatermarkLag: 10_000 }).maxWatermarkLag).toBe(MAX_WATERMARK_LAG_CAP);
    expect(resolveCacheContractConfig({ maxWatermarkLag: -1 }).maxWatermarkLag).toBe(0);
    expect(resolveCacheContractConfig({ maxWatermarkLag: 1.5 }).maxWatermarkLag).toBe(0);
  });
});

describe("control events", () => {
  it("a skipped sequence fails closed until resync", () => {
    let r = live();
    r = applyEvent(r, { kind: "watermark", sequence: 12, watermark: 6 });
    expect(r.gap).toBe(true);
    r = applyEvent(r, { kind: "lease", sequence: 13, until: T0 + 2 * LEASE });
    expect(r.gap).toBe(true);
    expect(decideCache(AUTHORIZED, r, FRESH, T0).action).toBe("bypass");
    r = resyncedRecord(13, 6, 3, T0 + 2 * LEASE);
    expect(decideCache(AUTHORIZED, r, { policyEpoch: 3, watermark: 6 }, T0).action).toBe("serve");
  });

  it("duplicates are ignored and values only move forward", () => {
    const r = applyEvent(live(), { kind: "policy", sequence: 11, epoch: 4 });
    expect(applyEvent(r, { kind: "policy", sequence: 11, epoch: 4 })).toEqual(r);
    expect(applyEvent(r, { kind: "policy", sequence: 12, epoch: 2 }).policyEpoch).toBe(4);
    expect(applyEvent(r, { kind: "watermark", sequence: 12, watermark: 1 }).watermark).toBe(5);
  });
});

describe("cache key", () => {
  const base: CacheKeyParts = {
    tenant: "t1",
    authzScope: "s",
    policyEpoch: 3,
    normalizedQuery: "q",
    schemaVersion: "v1",
    searchSpaceVersion: "sp1",
  };

  it("changes when any bound part changes", () => {
    const k = cacheKey(base);
    const variants: Partial<CacheKeyParts>[] = [
      { tenant: "t2" },
      { authzScope: "s2" },
      { policyEpoch: 4 },
      { normalizedQuery: "q2" },
      { schemaVersion: "v2" },
      { searchSpaceVersion: "sp2" },
    ];
    for (const v of variants) expect(cacheKey({ ...base, ...v })).not.toBe(k);
  });

  it("cannot be forged by moving a separator between parts", () => {
    expect(cacheKey({ ...base, tenant: "a|b", authzScope: "c" })).not.toBe(
      cacheKey({ ...base, tenant: "a", authzScope: "b|c" }),
    );
  });
});

describe("read-through", () => {
  it("a fresh hit makes no source lookup; a miss reads once and is admitted", async () => {
    let lookups = 0;
    const source = async () => {
      lookups += 1;
      return "from-source";
    };
    const hit = await readThrough(AUTHORIZED, live(), FRESH, T0, () => "from-cache", source);
    expect(hit.value).toBe("from-cache");
    expect(lookups).toBe(0);
    const miss = await readThrough(AUTHORIZED, live(), null, T0, () => "from-cache", source);
    expect(miss.value).toBe("from-source");
    expect(miss.store).toEqual({ policyEpoch: 3, watermark: 5 });
    expect(lookups).toBe(1);
    const rt = await readThrough({ ...AUTHORIZED, flags: { realtime: true } }, live(), FRESH, T0, () => "x", source);
    expect(rt.store).toBeNull();
    expect(lookups).toBe(2);
  });
});

// ---------------------------------------------------------------------
// Generated traces against an independent model.

/** Small deterministic PRNG (mulberry32). */
function rng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

interface ModelState {
  /** Ground truth held by the authorities. */
  trueEpoch: number;
  trueWatermark: number;
  /** What the control plane has heard, in its own terms. */
  heardSeq: number;
  lostSomething: boolean;
  heardEpoch: number;
  heardWatermark: number;
  leaseUntil: number;
}

/** Expected serve decision, from the design text alone. */
function modelServes(
  m: ModelState,
  flags: { realtime: boolean; cacheDisabled: boolean },
  entry: CachedStamp | null,
  now: number,
  lag: number,
): boolean {
  if (flags.realtime || flags.cacheDisabled) return false;
  if (m.lostSomething) return false;
  if (now >= m.leaseUntil) return false;
  if (m.trueEpoch !== m.heardEpoch) return false;
  if (entry === null) return false;
  if (entry.policyEpoch !== m.heardEpoch) return false;
  return m.heardWatermark - entry.watermark <= lag;
}

describe("generated traces with event loss, duplicates, lease expiry and revocation", () => {
  it("matches the model, never serves a revoked epoch, and hits make no lookup", async () => {
    for (let seed = 1; seed <= 200; seed += 1) {
      const rand = rng(seed);
      const lag = Math.floor(rand() * 3);
      const config = resolveCacheContractConfig({ maxWatermarkLag: lag });
      let now = T0;
      let seq = 1;
      let record: ControlRecord = resyncedRecord(seq, 1, 1, now + LEASE);
      const m: ModelState = {
        trueEpoch: 1,
        trueWatermark: 1,
        heardSeq: seq,
        lostSomething: false,
        heardEpoch: 1,
        heardWatermark: 1,
        leaseUntil: now + LEASE,
      };
      let entry: CachedStamp | null = null;
      let lastDelivered: ControlEvent | null = null;
      let lookups = 0;
      let bypasses = 0;
      for (let step = 0; step < 120; step += 1) {
        const roll = rand();
        if (roll < 0.45) {
          // The authorities change something and push it.
          seq += 1;
          const r2 = rand();
          let event: ControlEvent;
          if (r2 < 0.4) {
            m.trueWatermark += 1;
            event = { kind: "watermark", sequence: seq, watermark: m.trueWatermark };
          } else if (r2 < 0.6) {
            m.trueEpoch += 1;
            event = { kind: "policy", sequence: seq, epoch: m.trueEpoch };
          } else {
            event = { kind: "lease", sequence: seq, until: now + LEASE };
          }
          if (rand() < 0.08) {
            // Lost in transit.
            continue;
          }
          if (seq !== m.heardSeq + 1) m.lostSomething = true;
          if (!m.lostSomething) {
            if (event.kind === "watermark") m.heardWatermark = event.watermark;
            if (event.kind === "policy") m.heardEpoch = event.epoch;
            if (event.kind === "lease") m.leaseUntil = Math.max(m.leaseUntil, event.until);
          }
          m.heardSeq = seq;
          record = applyEvent(record, event);
          lastDelivered = event;
        } else if (roll < 0.5 && lastDelivered !== null) {
          // Redelivery of the last event changes nothing.
          const before = record;
          record = applyEvent(record, lastDelivered);
          expect(record).toEqual(before);
        } else if (roll < 0.62) {
          now += Math.floor(rand() * LEASE * 0.6);
        } else if (roll < 0.66) {
          // Resync from the authorities clears a gap.
          seq += 1;
          record = resyncedRecord(seq, m.trueWatermark, m.trueEpoch, now + LEASE);
          Object.assign(m, {
            heardSeq: seq,
            lostSomething: false,
            heardEpoch: m.trueEpoch,
            heardWatermark: m.trueWatermark,
            leaseUntil: now + LEASE,
          });
        } else {
          // A read, authorized synchronously at the true epoch.
          const flags = { realtime: rand() < 0.1, cacheDisabled: rand() < 0.1 };
          const request = { flags, authorizedEpoch: m.trueEpoch };
          const want = modelServes(m, flags, entry, now, lag);
          const got: ReadThrough<string> = await readThrough(
            request,
            record,
            entry,
            now,
            () => "cached",
            async () => {
              lookups += 1;
              return "source";
            },
            config,
          );
          expect(got.decision.action === "serve", `seed ${seed} step ${step}`).toBe(want);
          if (got.decision.action === "serve") {
            expect(entry?.policyEpoch).toBe(m.trueEpoch);
            expect(got.value).toBe("cached");
          } else {
            bypasses += 1;
            if (got.store !== null) {
              expect(got.store.policyEpoch).toBe(m.trueEpoch);
              entry = got.store;
            }
          }
        }
      }
      expect(lookups).toBe(bypasses);
    }
  });

  it("stampFor refuses a record that cannot vouch for a result", () => {
    expect(stampFor(live({ gap: true }))).toBeNull();
    expect(stampFor(live({ policyEpoch: null }))).toBeNull();
    expect(stampFor(live({ watermark: null }))).toBeNull();
    expect(stampFor(live())).toEqual(FRESH);
  });
});
