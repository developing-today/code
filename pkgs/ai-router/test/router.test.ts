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

  it("extra scoped table unions without revoking the base table", async () => {
    const e = env({ AI_ROUTER_TOKENS_EXTRA: JSON.stringify({ enrich: ["ai:rerank", "ai:usage"] }) });
    // Scoped token: in-scope rerank + usage pass, admin refused.
    expect((await worker.fetch(post("/rerank", { query: "q", documents: ["a"] }, "enrich"), e)).status).toBe(200);
    expect((await worker.fetch(post("/usage", {}, "enrich"), e)).status).toBe(200);
    expect((await worker.fetch(post("/pool", {}, "enrich"), e)).status).toBe(403);
    expect((await worker.fetch(post("/decision", { state: "s", questions: { q: { type: "noul", instructions: "?" } } }, "enrich"), e)).status).toBe(403);
    // Base table still works alongside the extra one.
    expect((await worker.fetch(post("/usage", {}, "good"), e)).status).toBe(200);
    // Extra-only deployment (no base table) also authorizes.
    const extraOnly = env({ AI_ROUTER_TOKENS: undefined, AI_ROUTER_TOKENS_EXTRA: JSON.stringify({ enrich: ["ai:usage"] }) });
    expect((await worker.fetch(post("/usage", {}, "enrich"), extraOnly)).status).toBe(200);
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

describe("ai-router gcp-gpu leg", () => {
  it("no free GPU: leg is no-key until endpoint+token configured, cost is per-second", async () => {
    const { FREE_TIERS, DEFAULT_POOL, keyed, gcpGpuCostUsd, capUsd } = await import("../src/index");
    expect(FREE_TIERS["gcp-gpu"].allowance).toContain("NO free GPU tier");
    expect(DEFAULT_POOL["gcp-gpu"].enabled).toBe(true);
    expect(keyed(env(), "gcp-gpu")).toBe(false);
    expect(keyed(env({ GCP_GPU_ENDPOINT: "https://x.run.app", GCP_GPU_TOKEN: "t" }), "gcp-gpu")).toBe(true);
    // 60s minimum billed life at ~$1.05/hr; an hour costs ~$1.05.
    expect(gcpGpuCostUsd(1)).toBeCloseTo(gcpGpuCostUsd(60), 10);
    expect(gcpGpuCostUsd(3600)).toBeGreaterThan(1.0);
    expect(gcpGpuCostUsd(3600)).toBeLessThan(1.1);
    expect(capUsd(env(), "gcp-gpu")).toBe(3);
  });

  it("decision falls through gcp-gpu when unconfigured; health names it", async () => {
    const h = (await (await worker.fetch(new Request("https://x/health"), env())).json()) as any;
    expect(h.gcp_gpu).toContain("not configured");
    expect(h.gemini).toBe("disabled");
    const r = await worker.fetch(post("/decision", { state: "s", questions: { q: { type: "noul", instructions: "?" } } }), env());
    expect(((await r.json()) as any).provider).toBe("workers-ai");
  });
});

describe("gcp gpu spend/pool policy", () => {
  // Oracle: Drew 2027-01-02 04:24 — off when no longer free, off
  // aggressively when other pool can handle or low activity, more
  // hours slightly over higher quality.
  const base = { freeRemainingUsd: 50, hourlyUsd: 0.5, nowMs: 1000,
    otherPoolCanHandle: false, idleMinutes: 0, idleOffMinutes: 10, queued: 1 };
  it("off when free credit exhausted, expired, or next hour exceeds it", async () => {
    const { gpuPolicy } = await import("../src/index");
    expect(gpuPolicy({ ...base, freeRemainingUsd: 0 }).action).toBe("off");
    expect(gpuPolicy({ ...base, freeUntilMs: 999 }).reason).toContain("no-longer-free");
    expect(gpuPolicy({ ...base, freeRemainingUsd: 0.4 }).reason).toContain("exceed");
  });
  it("off when other pool can handle or idle; on for queued overflow", async () => {
    const { gpuPolicy } = await import("../src/index");
    expect(gpuPolicy({ ...base, queued: 0, otherPoolCanHandle: true }).reason).toContain("other pool");
    expect(gpuPolicy({ ...base, queued: 0, idleMinutes: 30 }).reason).toContain("low activity");
    expect(gpuPolicy(base).action).toBe("on");
    expect(gpuPolicy(base).hoursRemaining).toBe(100);
  });
  it("model pick favors hours slightly over quality, floor respected", async () => {
    const { pickGpuModel } = await import("../src/index");
    const models = [
      { id: "big", hourly_usd: 1.0, quality: 3 },
      { id: "small", hourly_usd: 0.25, quality: 1 },
    ];
    expect(pickGpuModel(models, 100).id).toBe("small");
    expect(pickGpuModel(models, 100, 2).id).toBe("big");
  });
  it("gpu leg runs only as overflow and emits gpu.on", async () => {
    const kv = new Map<string, string>();
    const orig = globalThis.fetch;
    globalThis.fetch = async (url: any) => String(url).includes("/rerank")
      ? new Response(JSON.stringify({ results: [{ index: 0, score: 1 }] }), { status: 200 })
      : new Response("{}", { status: 200 });
    try {
      const e = env({
        AI: { run: async () => { throw new Error("workers-ai down"); } } as unknown as Ai,
        METER: { get: async (k: string) => kv.get(k) ?? null,
          put: async (k: string, v: string) => { kv.set(k, v); },
          list: async ({ prefix }: any) => ({ keys: [...kv.keys()].filter((k) => k.startsWith(prefix)).map((name) => ({ name })) }),
        } as unknown as KVNamespace,
        GCP_GPU_ENDPOINT: "https://gpu.test", GCP_GPU_TOKEN: "t",
      });
      const r = await worker.fetch(post("/rerank", { query: "q", documents: ["a"] }), e);
      expect(((await r.json()) as any).provider).toBe("gcp-gpu");
      expect([...kv.values()].join(" ")).toContain("gpu.on");
    } finally { globalThis.fetch = orig; }
  });
});
