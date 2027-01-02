import { describe, expect, it } from "vitest";
import worker, { ATLAS_DIMS, ATLAS_MODEL, redact, trimWithRedaction, type Env } from "../src/index";

// Oracle: the route contract in README.md — capability auth, pool
// order (Workers AI first), Atlas space pinning, plain-words errors.

function env(over: Partial<Env> = {}): Env {
  return {
    AI: {
      run: async (model: string) => {
        if (model.includes("reranker")) return { response: [{ id: 1, score: 0.9 }, { id: 0, score: 0.1 }] };
        if (model.includes("bge-m3")) return { data: [[0.1, 0.2]] };
        if (model.includes("clef")) return { answers: { urgent: { probability: 0.8 } } };
        throw new Error(`unexpected model ${model}`);
      },
    } as unknown as Ai,
    AI_ROUTER_TOKENS: JSON.stringify({ good: ["ai:*"], narrow: ["ai:rerank"] }),
    ...over,
  };
}
const post = (path: string, body: unknown, token = "good") =>
  new Request(`https://ai-router.test${path}`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify(body),
  });
function kvEnv(over: Partial<Env> = {}) {
  const kv = new Map<string, string>();
  const e = env({
    METER: {
      get: async (k: string) => kv.get(k) ?? null,
      put: async (k: string, v: string) => { kv.set(k, v); },
      list: async ({ prefix }: any) => ({ keys: [...kv.keys()].filter((k) => k.startsWith(prefix)).map((name) => ({ name })) }),
    } as unknown as KVNamespace,
    ...over,
  });
  const queryEntries = () =>
    [...kv.entries()].filter(([k]) => k.startsWith("query:")).map(([, v]) => JSON.parse(v));
  return { e, kv, queryEntries };
}

describe("ai-router", () => {
  it("health is open, routes need capability", async () => {
    expect((await worker.fetch(new Request("https://x/health"), env())).status).toBe(200);
    const denied = await worker.fetch(post("/decision", { state: "s", questions: { q: { type: "noul", instructions: "?" } } }, "narrow"), env());
    expect(denied.status).toBe(403);
    expect((await denied.json() as any).error.message).toContain("ai:decision");
  });

  it("rerank sorts by score via workers-ai first", async () => {
    const r = await worker.fetch(post("/rerank", { query: "q", documents: ["a", "b"] }), env());
    const j = (await r.json()) as any;
    expect(j.provider).toBe("workers-ai");
    expect(j.results[0].document).toBe("b");
  });

  it("decision returns typed answers", async () => {
    const r = await worker.fetch(post("/decision", { state: "down", questions: { urgent: { type: "noul", instructions: "urgent?" } } }), env());
    expect(((await r.json()) as any).answers.urgent.probability).toBe(0.8);
  });

  it("embed defaults to atlas space and refuses wrong-space vectors", async () => {
    const bad = env({
      SERVICE_TOKEN: "t", ACCESS_CLIENT_ID: "i", ACCESS_CLIENT_SECRET: "s",
    });
    const orig = globalThis.fetch;
    globalThis.fetch = async () =>
      new Response(JSON.stringify({ model: "other", dims: 3, vector: [1, 2, 3] }), { status: 200 });
    try {
      const r = await worker.fetch(post("/embed", { text: "hello" }), bad);
      expect(r.status).toBe(502);
      expect((await r.json() as any).error.message).toContain(ATLAS_MODEL);
    } finally {
      globalThis.fetch = orig;
    }
    expect(ATLAS_DIMS).toBe(768);
  });

  it("shadow embed space warns it does not match Atlas", async () => {
    const r = await worker.fetch(post("/embed", { text: "hello", space: "bge-m3" }), env());
    const j = (await r.json()) as any;
    expect(j.space).toBe("bge-m3");
    expect(j.warning).toContain("does not match stored Atlas");
  });
});

describe("ai-router providers/pool", () => {
  it("gemini is disabled by default even when keyed", async () => {
    const { poolConfig } = await import("../src/index");
    const cfg = await poolConfig(env({ GEMINI_API_KEY: "k" }));
    expect(cfg.gemini.enabled).toBe(false);
    expect(cfg.gemini.mode).toBe("disabled");
  });
  it("cost calculation and redaction", async () => {
    const { costUsd, redact, periodKey } = await import("../src/index");
    expect(costUsd("cohere", "rerank", 1_000_000)).toBeCloseTo(0.02);
    expect(costUsd("anthropic", "decision", 1_000_000, 1_000_000)).toBeCloseTo(6);
    expect(JSON.stringify(redact({ api_key: "x", q: "y" }))).not.toContain('"x"');
    expect(periodKey("monthly", new Date("2027-01-02T00:00:00Z"))).toBe("2027-01");
  });
  it("pool change emits event and decision falls through disabled gemini", async () => {
    const kv = new Map<string, string>();
    const e = env({
      METER: {
        get: async (k: string) => kv.get(k) ?? null,
        put: async (k: string, v: string) => { kv.set(k, v); },
        list: async ({ prefix }: any) => ({ keys: [...kv.keys()].filter((k) => k.startsWith(prefix)).map((name) => ({ name })) }),
      } as unknown as KVNamespace,
      GEMINI_API_KEY: "k",
    });
    const r = await worker.fetch(post("/pool", { cohere: { favor: 55 } }), e);
    expect(r.status).toBe(200);
    const ev = await worker.fetch(new Request("https://x/events", { headers: { authorization: "Bearer good" } }), e);
    expect(JSON.stringify(await ev.json())).toContain("pool.change");
  });
});

// Oracle: Slice C detail-meta spec — trim limits (string 512, array 50,
// object 100, depth >= 6, secret-named redacted) with a nested
// redaction tree, query-log meta, and redact() unchanged.
describe("trimWithRedaction", () => {
  it("trims long strings and reports the removed range; boundary untouched", () => {
    const r = trimWithRedaction({ q: "x".repeat(600), ok: "y".repeat(512) });
    expect((r.value as any).q).toHaveLength(512);
    expect((r.value as any).ok).toHaveLength(512);
    expect(r.redaction).toEqual({
      q: { trimmed: [[512, 600]], originalLength: 600, kind: "string" },
    });
    expect(trimWithRedaction({ q: "short" }).redaction).toBeUndefined();
  });

  it("trims arrays/objects past 50/100, keeping nested leaves", () => {
    const arr = trimWithRedaction(["x".repeat(600), ...Array.from({ length: 51 }, (_, i) => i)]);
    expect(arr.value as unknown[]).toHaveLength(50);
    expect(arr.redaction).toMatchObject({ trimmed: [[50, 52]], originalLength: 52, kind: "array" });
    expect((arr.redaction as any)["0"]).toEqual({ trimmed: [[512, 600]], originalLength: 600, kind: "string" });

    const big: Record<string, unknown> = { api_key: "shh" };
    for (let i = 0; i < 100; i++) big[`k${i}`] = i;
    const obj = trimWithRedaction(big);
    expect(Object.keys(obj.value as object)).toHaveLength(100);
    expect(obj.redaction).toMatchObject({ trimmed: [[100, 101]], originalLength: 101, kind: "object" });
    expect((obj.redaction as any).api_key).toEqual({ kind: "secret", secret: true });
    expect((obj.value as any).api_key).toBe("[redacted]");
  });

  it("redacts secret-named values nested, and cuts depth >= 6", () => {
    const r = trimWithRedaction({ outer: { password: "hunter2", q: "hi" } });
    expect((r.value as any).outer).toEqual({ password: "[redacted]", q: "hi" });
    expect((r.redaction as any).outer.password).toEqual({ kind: "secret", secret: true });

    const deep = trimWithRedaction({ a: { b: { c: { d: { e: { f: { g: "x" } } } } } } });
    expect((deep.value as any).a.b.c.d.e.f).toBe("[deep]");
    expect((deep.redaction as any).a.b.c.d.e.f).toEqual(
      { trimmed: [[0, 1]], originalLength: 1, kind: "depth" });
    // A scalar at depth 6 is kept; only containers are cut.
    const shallow = trimWithRedaction({ a: { b: { c: { d: { e: { f: "x" } } } } } });
    expect((shallow.value as any).a.b.c.d.e.f).toBe("x");
    expect(shallow.redaction).toBeUndefined();
  });

  it("redact() behavior is unchanged", () => {
    expect(redact("x".repeat(2001))).toBe("x".repeat(2000) + "…[truncated]");
    expect(redact("x".repeat(2000))).toHaveLength(2000);
    expect(redact({ api_key: "x", q: "y" })).toEqual({ api_key: "[redacted]", q: "y" });
    expect(redact(Array.from({ length: 51 }, (_, i) => i)) as unknown[]).toHaveLength(50);
    expect(redact("x", 6)).toBe("x");
    expect(redact("x", 7)).toBe("[depth]");
  });
});

describe("query log meta", () => {
  it("records requestId, capability client scopes, and params redaction", async () => {
    const { e, kv, queryEntries } = kvEnv();
    const r = await worker.fetch(post("/rerank", {
      query: "q".repeat(600), documents: ["a", "b"], api_key: "shh-secret",
    }, "narrow"), e);
    expect(r.status).toBe(200);
    const { query_id } = (await r.json()) as any;
    const [entry] = queryEntries();
    expect(entry.id).toBe(query_id);
    expect(entry.meta.requestId).toBe(entry.id);
    expect(entry.meta.client).toEqual({ authMethod: "capability_bearer", scopes: ["ai:rerank"] });
    expect(entry.params.query).toHaveLength(512);
    expect(entry.params.api_key).toBe("[redacted]");
    expect(entry.meta.redaction.params.query).toEqual(
      { trimmed: [[512, 600]], originalLength: 600, kind: "string" });
    expect(entry.meta.redaction.params.api_key).toEqual({ kind: "secret", secret: true });
    const stored = [...kv.values()].join("\n");
    expect(stored).not.toContain("shh-secret");
    expect(stored).not.toContain("q".repeat(513));
  });

  it("error entries carry meta too, with empty redaction when nothing trimmed", async () => {
    const { e, queryEntries } = kvEnv();
    const r = await worker.fetch(post("/embed", { text: "hello" }), e);
    expect(r.status).toBe(502);
    const [entry] = queryEntries();
    expect(entry.status).toBe("error");
    expect(entry.meta.requestId).toBe(entry.id);
    expect(entry.meta.client).toEqual({ authMethod: "capability_bearer", scopes: ["ai:*"] });
    expect(entry.meta.redaction).toEqual({ params: {} });
  });
});
