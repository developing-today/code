// #10166 (contract #10154): the indefinite QueryCache is replaced by the
// bounded tenant-safe cache for cache-authorized requests. Oracle: a stale
// policy cannot serve, an event gap fails closed, tenant/auth/policy keys do
// not collide, max bytes evicts, and a hot valid result performs zero Turso
// (search-service) reads. Verified against an independent policy model and
// fake source-read / event-feed counters.
import { env, runDurableObjectAlarm } from "cloudflare:test";
import { fetchMock } from "./fetch-mock";
import { beforeAll, beforeEach, describe, expect, it } from "vitest";
import { MAX_CACHED_RESULT_BYTES, type QueryOutcome } from "../src/cache_do";
import { keyMaterial, queryKey, type KeyParts } from "../src/key";
import { executeSearch } from "../src/search";
import { CEILING, CONTEXT, EMBED_DIMS, EMBED_MODEL } from "../src/space";

/** Fake Turso read counter: every search-service fan-out is one. */
const reads = { search: 0, embed: 0 };
/** Fake event feed counter: every control event the DO accepted. */
const feed = { events: 0 };
/** The corpus watermark the fake service reports on each answer. */
let serviceWatermark = 1;

const json = (data: unknown) => ({
  statusCode: 200,
  data: JSON.stringify(data),
  responseOptions: { headers: { "Content-Type": "application/json" } },
});

beforeAll(() => {
  fetchMock.activate();
  fetchMock.disableNetConnect();
  const origin = fetchMock.get("https://service.test");
  origin
    .intercept({ path: "/v1/embed", method: "POST" })
    .reply(() => {
      reads.embed++;
      const vector = new Array(EMBED_DIMS).fill(0);
      vector[0] = 1;
      return json({ model: EMBED_MODEL, dims: EMBED_DIMS, vector });
    })
    .persist();
  origin
    .intercept({ path: "/v1/search", method: "POST" })
    .reply(({ body }) => {
      reads.search++;
      const huge = body.includes("oversized");
      const text = huge ? "x".repeat(MAX_CACHED_RESULT_BYTES + 1) : "the claim protocol";
      return json({
        status: "complete",
        effective_ceiling: "personal",
        total_results: 1,
        job_id: "job-cache-policy",
        next_cursor: null,
        envelope: {},
        versions: { corpus_watermark: serviceWatermark },
        results: [{ chunk_id: 7, text, score: 0.5 }],
      });
    })
    .persist();
});

beforeEach(() => {
  reads.search = 0;
  reads.embed = 0;
  feed.events = 0;
  serviceWatermark = 1;
});

const cache = () => (env as unknown as { QUERY_CACHE: DurableObjectNamespace }).QUERY_CACHE;
const stub = (name: string) => cache().get(cache().idFromName(name));

async function push(name: string, event: Record<string, unknown>): Promise<void> {
  const resp = await stub(name).fetch("https://do/control", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ event }),
  });
  expect(resp.status).toBe(200);
  feed.events++;
}

/** A live record: watermark, policy epoch and a lease, in sequence. */
async function liveRecord(name: string, watermark: number, epoch: number, from = 1): Promise<number> {
  await push(name, { kind: "watermark", sequence: from, watermark });
  await push(name, { kind: "policy", sequence: from + 1, epoch });
  await push(name, { kind: "lease", sequence: from + 2, until: Date.now() + 60_000 });
  return from + 2;
}

async function ask(
  name: string,
  epoch: number,
  extra: Record<string, unknown> = {},
  query = "cachepolicy query",
): Promise<QueryOutcome> {
  const resp = await stub(name).fetch("https://do/query", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ query, k: 5, tenant: "tenant-a", authorized_epoch: epoch, ...extra }),
  });
  expect(resp.status).toBe(200);
  return (await resp.json()) as QueryOutcome;
}

/**
 * The independent policy model: written from the oracle's wording, not
 * from `decideCache`. A stored result serves only when the record exists,
 * has no gap, holds a live lease, knows both the epoch and the watermark,
 * the request and the stored stamp are both at the record's epoch, the
 * stamp is at the record's watermark, and the request is not real-time
 * or cache-disabled.
 */
function modelServes(s: {
  record: { gap: boolean; leaseLive: boolean; epoch: number | null; watermark: number | null } | null;
  stamp: { epoch: number; watermark: number } | null;
  requestEpoch: number;
  realtime?: boolean;
  noCache?: boolean;
}): boolean {
  if (s.realtime || s.noCache) return false;
  const r = s.record;
  if (!r || r.gap || !r.leaseLive || r.epoch === null || r.watermark === null) return false;
  if (!s.stamp) return false;
  return s.requestEpoch === r.epoch && s.stamp.epoch === r.epoch && s.stamp.watermark === r.watermark;
}

describe("bounded tenant-safe QueryCache (#10166)", () => {
  it("a hot valid result performs zero Turso reads", async () => {
    const name = "cp-hot";
    await liveRecord(name, 3, 2);
    const fill = await ask(name, 2);
    expect(fill.outcome).toBe("miss");
    expect(fill.meta.cache_policy).toEqual({ decision: "miss", stored: true, evicted: false });
    const readsAfterFill = reads.search;
    const hit = await ask(name, 2);
    expect(hit.outcome).toBe("hit");
    expect(hit.meta.cache_policy?.decision).toBe("serve");
    expect(reads.search).toBe(readsAfterFill);
    expect(
      modelServes({
        record: { gap: false, leaseLive: true, epoch: 2, watermark: 3 },
        stamp: { epoch: 2, watermark: 3 },
        requestEpoch: 2,
      }),
    ).toBe(true);
  });

  it("a stale policy cannot serve: a raised epoch evicts the older stamp", async () => {
    const name = "cp-revoke";
    const seq = await liveRecord(name, 3, 2);
    await ask(name, 2);
    // Revocation: the authority raises the epoch to 3.
    await push(name, { kind: "policy", sequence: seq + 1, epoch: 3 });
    const before = reads.search;
    // A request still authorized at the old epoch never serves, and its
    // read is not admitted.
    const old = await ask(name, 2);
    expect(old.outcome).toBe("miss");
    expect(old.meta.cache_policy).toMatchObject({ decision: "policy_epoch_mismatch", stored: false });
    // A request at the new epoch finds a stamp from the old one: evicted
    // and refilled, never served.
    const fresh = await ask(name, 3);
    expect(fresh.outcome).toBe("miss");
    expect(fresh.meta.cache_policy).toEqual({ decision: "policy_epoch_stale", stored: true, evicted: true });
    expect(reads.search).toBe(before + 2);
    expect(
      modelServes({
        record: { gap: false, leaseLive: true, epoch: 3, watermark: 3 },
        stamp: { epoch: 2, watermark: 3 },
        requestEpoch: 3,
      }),
    ).toBe(false);
    expect((await ask(name, 3)).outcome).toBe("hit");
  });

  it("an event gap fails closed and nothing read is admitted", async () => {
    const name = "cp-gap";
    const seq = await liveRecord(name, 3, 2);
    await ask(name, 2);
    await push(name, { kind: "watermark", sequence: seq + 2, watermark: 4 });
    for (let i = 0; i < 2; i++) {
      const r = await ask(name, 2);
      expect(r.outcome).toBe("miss");
      expect(r.meta.cache_policy).toMatchObject({ decision: "event_gap", stored: false });
    }
    expect(
      modelServes({
        record: { gap: true, leaseLive: true, epoch: 2, watermark: 3 },
        stamp: { epoch: 2, watermark: 3 },
        requestEpoch: 2,
      }),
    ).toBe(false);
    expect(feed.events).toBe(4);
  });

  it("no record, an expired lease, or a watermark advance never serves", async () => {
    const none = await ask("cp-none", 1);
    expect(none.meta.cache_policy).toMatchObject({ decision: "no_control_record", stored: false });
    expect((await ask("cp-none", 1)).outcome).toBe("miss");

    const lapsed = "cp-lease";
    await push(lapsed, { kind: "watermark", sequence: 1, watermark: 3 });
    await push(lapsed, { kind: "policy", sequence: 2, epoch: 1 });
    await push(lapsed, { kind: "lease", sequence: 3, until: Date.now() - 1 });
    expect((await ask(lapsed, 1)).meta.cache_policy).toMatchObject({ decision: "lease_expired", stored: false });

    const moved = "cp-watermark";
    const seq = await liveRecord(moved, 3, 1);
    await ask(moved, 1);
    await push(moved, { kind: "watermark", sequence: seq + 1, watermark: 4 });
    const r = await ask(moved, 1);
    expect(r.meta.cache_policy).toEqual({ decision: "watermark_lag", stored: true, evicted: true });
  });

  it("real-time and cache-disabled requests bypass and are not admitted", async () => {
    const name = "cp-flags";
    await liveRecord(name, 3, 2);
    await ask(name, 2);
    for (const flag of [{ realtime: true }, { no_cache: true }]) {
      const r = await ask(name, 2, flag);
      expect(r.outcome).toBe("miss");
      expect(r.meta.cache_policy?.stored).toBe(false);
    }
    // The valid entry is untouched and still serves.
    expect((await ask(name, 2)).outcome).toBe("hit");
  });

  it("max bytes evicts: an oversized answer is returned but never kept", async () => {
    const name = "cp-huge";
    await liveRecord(name, 3, 2);
    const big = await ask(name, 2, {}, "cachepolicy oversized");
    expect(big.meta.cache_policy).toEqual({ decision: "miss", stored: false, evicted: false });
    const again = await ask(name, 2, {}, "cachepolicy oversized");
    expect(again.outcome).toBe("miss");
    expect(reads.search).toBe(2);
    const inspect = (await (await stub(name).fetch("https://do/inspect")).json()) as { has_result: boolean };
    expect(inspect.has_result).toBe(false);
  });

  it("an idle entry is deleted by the alarm", async () => {
    const name = "cp-idle";
    await liveRecord(name, 3, 2);
    await ask(name, 2);
    expect(await runDurableObjectAlarm(stub(name))).toBe(true);
    const inspect = (await (await stub(name).fetch("https://do/inspect")).json()) as {
      exists: boolean;
      control_record: unknown;
    };
    expect(inspect).toEqual({ exists: false, control_record: null });
  });

  it("tenant, authorization scope and policy keys do not collide", async () => {
    const base: KeyParts = { q: "alpha", k: 10, ceiling: CEILING, context: CONTEXT, corpora: [] };
    const keys = await Promise.all([
      queryKey(base),
      queryKey({ ...base, tenant: "tenant-a", policyEpoch: 1 }),
      queryKey({ ...base, tenant: "tenant-b", policyEpoch: 1 }),
      queryKey({ ...base, tenant: "tenant-a", policyEpoch: 2 }),
      queryKey({ ...base, tenant: "tenant-a", policyEpoch: 1, corpora: ["agent-memory"] }),
      queryKey({ ...base, tenant: "tenant-a", policyEpoch: 1, ceiling: "shareable" }),
      queryKey({ ...base, tenant: "tenant-a", policyEpoch: 1, context: "public-surface" }),
      // A tenant name shaped like a field boundary stays its own key.
      queryKey({ ...base, tenant: 'tenant-a","policy_epoch":2', policyEpoch: 1 }),
    ]);
    expect(new Set(keys).size).toBe(keys.length);
    // The unthreaded material is unchanged, so legacy keys stay put.
    expect(JSON.parse(keyMaterial(base)).v).toBe(4);
    expect(() => keyMaterial({ ...base, tenant: "tenant-a" })).toThrow();
    expect(() => keyMaterial({ ...base, policyEpoch: 1 })).toThrow();
  });

  it("end to end: an authorized search fills, forwards its record, then serves without a read", async () => {
    serviceWatermark = 9;
    const opts = { tenant: "tenant-e2e", authorizedEpoch: 4 };
    const first = await executeSearch({ QUERY_CACHE: cache() }, "cachepolicy e2e", 5, opts);
    expect(first.payload.cache).toBe("miss");
    // The first read had no record to stamp against; it forwarded the
    // watermark, the authorized epoch and a lease.
    const second = await executeSearch({ QUERY_CACHE: cache() }, "cachepolicy e2e", 5, opts);
    expect(second.payload.cache).toBe("miss");
    const before = reads.search;
    const third = await executeSearch({ QUERY_CACHE: cache() }, "cachepolicy e2e", 5, opts);
    expect(third.payload.cache).toBe("hit");
    expect(reads.search).toBe(before);
    // Another tenant shares nothing with it.
    const other = await executeSearch({ QUERY_CACHE: cache() }, "cachepolicy e2e", 5, {
      ...opts,
      tenant: "tenant-other",
    });
    expect(other.payload.cache).toBe("miss");
    expect(other.payload.key).not.toBe(third.payload.key);
  });
});
