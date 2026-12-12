// #20619: the control-record producer — DO-level storage/apply of
// pushed events, entry stamps, and executeSearch tenant/epoch
// threading (fail closed when the pair does not resolve).
import { env } from "cloudflare:test";
import { describe, expect, it } from "vitest";
import { executeSearch } from "../src/search";
import { initialControlRecord, parseControlEvent, resolveCacheAuthorization } from "../src/control_record";

describe("control event parsing (#20619)", () => {
  it("accepts exactly the three event kinds with valid fields", () => {
    expect(parseControlEvent({ kind: "watermark", sequence: 1, watermark: 7 })).toEqual({
      kind: "watermark",
      sequence: 1,
      watermark: 7,
    });
    expect(parseControlEvent({ kind: "policy", sequence: 2, epoch: 3 })).toEqual({
      kind: "policy",
      sequence: 2,
      epoch: 3,
    });
    expect(parseControlEvent({ kind: "lease", sequence: 3, until: 1000 })).toEqual({
      kind: "lease",
      sequence: 3,
      until: 1000,
    });
  });
  it("refuses malformed events instead of coercing them", () => {
    for (const bad of [
      null,
      [],
      "x",
      {},
      { kind: "watermark", sequence: 0, watermark: 1 },
      { kind: "watermark", sequence: 1.5, watermark: 1 },
      { kind: "watermark", sequence: 1, watermark: -1 },
      { kind: "policy", sequence: 1, epoch: "3" },
      { kind: "lease", sequence: 1 },
      { kind: "other", sequence: 1, watermark: 1 },
    ]) {
      expect(parseControlEvent(bad)).toBeNull();
    }
  });
  it("the initial record is empty and unknown", () => {
    expect(initialControlRecord()).toEqual({
      sequence: 0,
      gap: false,
      watermark: null,
      policyEpoch: null,
      leaseUntil: 0,
    });
  });
  it("authorization requires both tenant and epoch", () => {
    expect(resolveCacheAuthorization({ tenant: "t1", authorizedEpoch: 4 })).toEqual({
      tenant: "t1",
      authorizedEpoch: 4,
    });
    expect(resolveCacheAuthorization({ tenant: "t1" })).toBeNull();
    expect(resolveCacheAuthorization({ authorizedEpoch: 4 })).toBeNull();
    expect(resolveCacheAuthorization({ tenant: "", authorizedEpoch: 4 })).toBeNull();
    expect(resolveCacheAuthorization({ tenant: "t1", authorizedEpoch: -1 })).toBeNull();
    expect(resolveCacheAuthorization({})).toBeNull();
  });
});

describe("the QueryCache DO holds a pushed control record (#20619)", () => {
  const cache = (env as unknown as { QUERY_CACHE: DurableObjectNamespace }).QUERY_CACHE;
  const stub = (name: string) => cache.get(cache.idFromName(name));
  const postControl = (name: string, body: unknown) =>
    stub(name).fetch("https://do/control", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
  const getControl = async (name: string) => {
    const resp = await stub(name).fetch("https://do/control");
    return (await resp.json()) as { record: Record<string, unknown> | null };
  };

  it("applies watermark, policy, and lease events in sequence", async () => {
    const name = "control-happy";
    expect((await getControl(name)).record).toBeNull();
    await postControl(name, { event: { kind: "watermark", sequence: 1, watermark: 7 } });
    await postControl(name, { event: { kind: "policy", sequence: 2, epoch: 3 } });
    const resp = await postControl(name, { event: { kind: "lease", sequence: 3, until: 9999 } });
    expect(resp.status).toBe(200);
    expect((await getControl(name)).record).toEqual({
      sequence: 3,
      gap: false,
      watermark: 7,
      policyEpoch: 3,
      leaseUntil: 9999,
    });
  });

  it("a skipped sequence sets the gap and stays failed closed", async () => {
    const name = "control-gap";
    await postControl(name, { event: { kind: "watermark", sequence: 1, watermark: 1 } });
    await postControl(name, { event: { kind: "policy", sequence: 3, epoch: 2 } });
    const { record } = await getControl(name);
    expect(record?.gap).toBe(true);
    expect(record?.sequence).toBe(3);
  });

  it("a duplicate sequence is ignored (at-least-once delivery)", async () => {
    const name = "control-dupe";
    await postControl(name, { event: { kind: "watermark", sequence: 1, watermark: 5 } });
    await postControl(name, { event: { kind: "watermark", sequence: 1, watermark: 9 } });
    const { record } = await getControl(name);
    expect(record?.watermark).toBe(5);
    expect(record?.gap).toBe(false);
  });

  it("refuses a malformed event with 400 and stores no record", async () => {
    const name = "control-malformed";
    const resp = await postControl(name, { event: { kind: "watermark", sequence: "1", watermark: 1 } });
    expect(resp.status).toBe(400);
    expect((await getControl(name)).record).toBeNull();
  });
});

describe("executeSearch tenant/epoch threading (#20619)", () => {
  function capturingCache() {
    const bodies: Record<string, unknown>[] = [];
    const stub = {
      fetch: async (_input: string, init?: { body?: string }) => {
        if (init?.body) bodies.push(JSON.parse(init.body) as Record<string, unknown>);
        return new Response(JSON.stringify({ outcome: "miss", result: [], meta: {} }), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      },
    };
    const ns = { idFromName: (name: string) => name, get: () => stub } as unknown as DurableObjectNamespace;
    return { env: { QUERY_CACHE: ns }, bodies };
  }

  it("threads tenant and authorized epoch to the DO when both resolve", async () => {
    const { env: e, bodies } = capturingCache();
    const { status } = await executeSearch(e, "q", 10, { tenant: "t1", authorizedEpoch: 4 });
    expect(status).toBe(200);
    expect(bodies[0]).toMatchObject({ tenant: "t1", authorized_epoch: 4 });
    expect(bodies[0]?.no_cache).toBeUndefined();
  });

  it("a lone tenant is unauthorized-for-cache: no threading, cache read bypassed", async () => {
    const { env: e, bodies } = capturingCache();
    await executeSearch(e, "q", 10, { tenant: "t1" });
    expect(bodies[0]?.tenant).toBeUndefined();
    expect(bodies[0]?.authorized_epoch).toBeUndefined();
    expect(bodies[0]?.no_cache).toBe(true);
  });

  it("no threading inputs keep the pre-threading DO body", async () => {
    const { env: e, bodies } = capturingCache();
    await executeSearch(e, "q", 10);
    expect(bodies[0]?.tenant).toBeUndefined();
    expect(bodies[0]?.no_cache).toBeUndefined();
  });
});
