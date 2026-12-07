import { env, SELF } from "cloudflare:test";
import { fetchMock } from "./fetch-mock";
import { beforeAll, describe, expect, it } from "vitest";
import { applyEvent, type ControlRecord } from "../src/cache_contract";
import {
  emptyControlRecord,
  forwardWatermarkToQueryCache,
  parseControlEvent,
  parseResyncRecord,
  policyPushEvents,
  watermarkPushEvents,
} from "../src/control_feed";
import { queryKey } from "../src/key";
import { CEILING, CONTEXT, EMBED_DIMS, EMBED_MODEL } from "../src/space";

// Oracle: issue #20619 acceptance criteria, against the #10154
// contract (cache_contract.ts) as the model: a QueryCache DO holds a
// pushed control record (events applied via applyEvent, gap on a
// skipped sequence); executeSearch supplies tenant + authorized
// epoch to the DO request; absent either, the fill is stored with
// no stamp (unauthorized-for-cache, fail closed).

const GATE = { Authorization: "Bearer test-gate-token" };

function cacheNs() {
  return (env as unknown as { QUERY_CACHE: DurableObjectNamespace }).QUERY_CACHE;
}

function stubFor(name: string) {
  const ns = cacheNs();
  return ns.get(ns.idFromName(name));
}

async function postControl(stub: DurableObjectStub, body: unknown) {
  const resp = await stub.fetch("https://do/control", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  return { status: resp.status, body: (await resp.json()) as { record?: ControlRecord; error?: unknown } };
}

async function getControl(stub: DurableObjectStub): Promise<ControlRecord | null> {
  const resp = await stub.fetch("https://do/control");
  return ((await resp.json()) as { record: ControlRecord | null }).record;
}

describe("parseControlEvent — malformed pushes are refused", () => {
  it("accepts the three contract event shapes", () => {
    expect(parseControlEvent({ kind: "watermark", sequence: 1, watermark: 5 })).toEqual({ kind: "watermark", sequence: 1, watermark: 5 });
    expect(parseControlEvent({ kind: "policy", sequence: 2, epoch: 3 })).toEqual({ kind: "policy", sequence: 2, epoch: 3 });
    expect(parseControlEvent({ kind: "lease", sequence: 3, until: 1000 })).toEqual({ kind: "lease", sequence: 3, until: 1000 });
  });

  it.each([null, [], "x", { kind: "nope", sequence: 1 }, { kind: "watermark", sequence: 0, watermark: 1 }, { kind: "watermark", sequence: 1.5, watermark: 1 }, { kind: "policy", sequence: 1, epoch: -1 }, { kind: "lease", sequence: 1 }])(
    "rejects %s",
    (bad) => {
      expect(parseControlEvent(bad)).toBeNull();
    },
  );

  it("parseResyncRecord requires all four fields well-formed", () => {
    expect(parseResyncRecord({ sequence: 9, watermark: 4, policyEpoch: 2, leaseUntil: 5000 })).toEqual({
      sequence: 9,
      gap: false,
      watermark: 4,
      policyEpoch: 2,
      leaseUntil: 5000,
    });
    expect(parseResyncRecord({ sequence: 9, watermark: 4 })).toBeNull();
  });
});

describe("forwarder event builders — consecutive sequences, lease renewed", () => {
  it("watermark push = watermark then lease at seq+1, seq+2, and applies cleanly", () => {
    const start = emptyControlRecord();
    const events = watermarkPushEvents(start, 7, 10_000, 60_000);
    expect(events.map((e) => e.sequence)).toEqual([1, 2]);
    const applied = events.reduce(applyEvent, start);
    expect(applied).toEqual({ sequence: 2, gap: false, watermark: 7, policyEpoch: null, leaseUntil: 70_000 });
  });

  it("policy push raises the epoch and renews the lease", () => {
    const events = policyPushEvents({ sequence: 2, gap: false, watermark: 7, policyEpoch: null, leaseUntil: 1 }, 3, 20_000);
    const applied = events.reduce(applyEvent, { sequence: 2, gap: false, watermark: 7, policyEpoch: null, leaseUntil: 1 } as ControlRecord);
    expect(applied.policyEpoch).toBe(3);
    expect(applied.leaseUntil).toBe(80_000);
  });

  it("a gapped record gets no push events (stays failed closed until resync)", () => {
    const gapped: ControlRecord = { sequence: 5, gap: true, watermark: 1, policyEpoch: 1, leaseUntil: 1 };
    expect(watermarkPushEvents(gapped, 9, 0)).toEqual([]);
    expect(policyPushEvents(gapped, 9, 0)).toEqual([]);
  });
});

describe("QueryCache DO — control record storage and event route (#20619 criterion 1)", () => {
  it("holds pushed events applied via applyEvent; a skipped sequence sets gap; resync clears it", async () => {
    const stub = stubFor("control-record-test-1");
    expect(await getControl(stub)).toBeNull();

    let model = emptyControlRecord();
    for (const event of [
      { kind: "watermark", sequence: 1, watermark: 5 },
      { kind: "policy", sequence: 2, epoch: 3 },
      { kind: "lease", sequence: 3, until: 999_000 },
    ]) {
      const { status, body } = await postControl(stub, { event });
      expect(status).toBe(200);
      model = applyEvent(model, parseControlEvent(event)!);
      expect(body.record).toEqual(model);
    }
    expect(await getControl(stub)).toEqual(model);

    // Skipped sequence: gap, exactly as applyEvent models it.
    const skipped = { kind: "watermark", sequence: 9, watermark: 6 };
    const { body } = await postControl(stub, { event: skipped });
    model = applyEvent(model, parseControlEvent(skipped)!);
    expect(body.record).toEqual(model);
    expect(body.record?.gap).toBe(true);

    // Malformed push refused, record untouched.
    const bad = await postControl(stub, { event: { kind: "watermark", sequence: "x", watermark: 1 } });
    expect(bad.status).toBe(400);
    expect(await getControl(stub)).toEqual(model);

    // Resync is the only gap-clearing path.
    const resync = await postControl(stub, { resync: { sequence: 20, watermark: 6, policyEpoch: 3, leaseUntil: 999_000 } });
    expect(resync.status).toBe(200);
    expect(resync.body.record).toEqual({ sequence: 20, gap: false, watermark: 6, policyEpoch: 3, leaseUntil: 999_000 });
  });

  it("forwardWatermarkToQueryCache delivers watermark + lease as pushed events", async () => {
    const record = await forwardWatermarkToQueryCache(cacheNs(), "control-record-test-2", 42, 100_000);
    expect(record).toEqual({ sequence: 2, gap: false, watermark: 42, policyEpoch: null, leaseUntil: 160_000 });
    const again = await forwardWatermarkToQueryCache(cacheNs(), "control-record-test-2", 43, 200_000);
    expect(again?.watermark).toBe(43);
    expect(again?.sequence).toBe(4);
  });
});

describe("tenant/epoch threading — stamped fill only when both are supplied and the epoch matches", () => {
  beforeAll(() => {
    fetchMock.activate();
    fetchMock.disableNetConnect();
    const origin = fetchMock.get("https://service.test");
    origin
      .intercept({ path: "/v1/embed", method: "POST" })
      .reply(() => {
        const vector = new Array(EMBED_DIMS).fill(0);
        vector[0] = 1.0;
        return {
          statusCode: 200,
          data: JSON.stringify({ model: EMBED_MODEL, dims: EMBED_DIMS, vector }),
          responseOptions: { headers: { "Content-Type": "application/json" } },
        };
      })
      .persist();
    origin
      .intercept({ path: "/v1/search", method: "POST" })
      .reply(() => ({
        statusCode: 200,
        data: JSON.stringify({
          status: "complete",
          effective_ceiling: "personal",
          total_results: 1,
          job_id: "job-control-test",
          next_cursor: null,
          envelope: {},
          results: [{ chunk_id: 1, text: "x", score: 0.5 }],
        }),
        responseOptions: { headers: { "Content-Type": "application/json" } },
      }))
      .persist();
  });

  async function inspectFor(query: string) {
    const resp = await SELF.fetch(`https://worker.test/v1/cache/inspect?query=${encodeURIComponent(query)}`, { headers: GATE });
    expect(resp.status).toBe(200);
    return (await resp.json()) as Record<string, unknown>;
  }

  it("a search with tenant + matching authorized epoch stores the contract stamp", async () => {
    const query = "control stamp query";
    const key = await queryKey({ q: query, k: 10, ceiling: CEILING, context: CONTEXT, corpora: [] });
    const stub = stubFor(key);
    await postControl(stub, { resync: { sequence: 3, watermark: 5, policyEpoch: 3, leaseUntil: Date.now() + 60_000 } });

    const resp = await SELF.fetch("https://worker.test/v1/search", {
      method: "POST",
      headers: { "Content-Type": "application/json", ...GATE },
      body: JSON.stringify({ query, tenant: "tenant-a", authorized_epoch: 3 }),
    });
    expect(resp.status).toBe(200);
    const meta = await inspectFor(query);
    expect(meta.tenant).toBe("tenant-a");
    expect(meta.authorized_epoch).toBe(3);
    expect(meta.stamp_policy_epoch).toBe(3);
    expect(meta.stamp_watermark).toBe(5);
  });

  it("absent tenant/epoch stores no stamp (unauthorized-for-cache, fail closed)", async () => {
    const query = "control nostamp query";
    const resp = await SELF.fetch("https://worker.test/v1/search", {
      method: "POST",
      headers: { "Content-Type": "application/json", ...GATE },
      body: JSON.stringify({ query }),
    });
    expect(resp.status).toBe(200);
    const meta = await inspectFor(query);
    expect(meta.stamp_policy_epoch).toBeNull();
    expect(meta.stamp_watermark).toBeNull();
  });

  it("a mismatched authorized epoch stores no stamp", async () => {
    const query = "control mismatch query";
    const key = await queryKey({ q: query, k: 10, ceiling: CEILING, context: CONTEXT, corpora: [] });
    const stub = stubFor(key);
    await postControl(stub, { resync: { sequence: 3, watermark: 5, policyEpoch: 3, leaseUntil: Date.now() + 60_000 } });
    const resp = await SELF.fetch("https://worker.test/v1/search", {
      method: "POST",
      headers: { "Content-Type": "application/json", ...GATE },
      body: JSON.stringify({ query, tenant: "tenant-a", authorized_epoch: 4 }),
    });
    expect(resp.status).toBe(200);
    const meta = await inspectFor(query);
    expect(meta.stamp_policy_epoch).toBeNull();
  });

  it("a malformed tenant/epoch on /v1/search is refused, not silently dropped", async () => {
    const resp = await SELF.fetch("https://worker.test/v1/search", {
      method: "POST",
      headers: { "Content-Type": "application/json", ...GATE },
      body: JSON.stringify({ query: "control bad epoch query", tenant: "t", authorized_epoch: -1 }),
    });
    expect(resp.status).toBe(400);
  });
});
