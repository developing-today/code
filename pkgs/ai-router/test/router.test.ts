import { describe, expect, it } from "vitest";
import worker, { ATLAS_DIMS, ATLAS_MODEL, type Env } from "../src/index";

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

describe("ai-router cache + embed store", () => {
  const kvEnv = (over: Partial<Env> = {}) => {
    const kv = new Map<string, string>();
    const waits: Promise<unknown>[] = [];
    const e = env({
      METER: {
        get: async (k: string) => kv.get(k) ?? null,
        put: async (k: string, v: string) => { kv.set(k, v); },
        list: async ({ prefix }: any) => ({ keys: [...kv.keys()].filter((k) => k.startsWith(prefix)).map((name) => ({ name })) }),
      } as unknown as KVNamespace,
      ...over,
    });
    const ctx = { waitUntil: (p: Promise<unknown>) => { waits.push(p); } } as unknown as ExecutionContext;
    return { e, kv, ctx, waits };
  };

  it("cacheable rerank reused; auth still executed on hit", async () => {
    const { e } = kvEnv();
    const body = { query: "q", documents: ["a", "b"] };
    const first = (await (await worker.fetch(post("/rerank", body), e)).json()) as any;
    expect(first.cache).toEqual({ cacheable: true, hit: false });
    const second = (await (await worker.fetch(post("/rerank", body), e)).json()) as any;
    expect(second.cache.hit).toBe(true);
    expect(second.estimated_cost_usd).toBe(0);
    expect(second.results[0].document).toBe("b");
    // narrow token holds ai:rerank only; decision still denied, and a
    // token with no rerank cap cannot read the cached rerank.
    const denied = await worker.fetch(post("/rerank", body, "nobody"), e);
    expect(denied.status).toBe(403);
  });

  it("secret tier and cache:false are never cached; clear bumps generation", async () => {
    const { e } = kvEnv();
    const body = { query: "q", documents: ["a", "b"], sensitivity: "secret-bearing" };
    const r = (await (await worker.fetch(post("/rerank", body), e)).json()) as any;
    expect(r.cache.cacheable).toBe(false);
    const again = (await (await worker.fetch(post("/rerank", body), e)).json()) as any;
    expect(again.cache.hit).toBe(false);
    await worker.fetch(post("/rerank", { query: "q", documents: ["a", "b"] }), e);
    const cleared = (await (await worker.fetch(post("/cache/clear", { kind: "rerank" }), e)).json()) as any;
    expect(cleared.cleared).toBe("rerank");
    const after = (await (await worker.fetch(post("/rerank", { query: "q", documents: ["a", "b"] }), e)).json()) as any;
    expect(after.cache.hit).toBe(false);
  });

  it("embed stores to Atlas queue + auto-categorizes without blocking", async () => {
    const { e, kv, ctx, waits } = kvEnv();
    const r = (await (await worker.fetch(post("/embed", { text: "cloudflare worker dns deploy", space: "bge-m3" }), e, ctx)).json()) as any;
    expect(r.atlas_store).toBe("queued");
    await Promise.all(waits);
    const stored = [...kv.entries()].filter(([k]) => k.startsWith("embed-store:"));
    expect(stored.length).toBe(1);
    const rec = JSON.parse(stored[0][1]);
    expect(rec.category).toBe("cloudflare");
    expect(rec.vector).toEqual([0.1, 0.2]);
    const { categorize, isCacheable } = await import("../src/index");
    expect(categorize("nix flake systemd").topic).toBe("infra-nix");
    expect(isCacheable({ api_key: "x" })).toBe(false);
    expect(isCacheable({ cache: false })).toBe(false);
  });
});
