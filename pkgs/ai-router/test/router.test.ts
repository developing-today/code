import { describe, expect, it } from "vitest";
import worker, { ATLAS_DIMS, ATLAS_MODEL, redact, trimWithRedaction, type Env } from "../src/index";

// Oracle: the route contract in README.md — capability auth, pool
// order (Workers AI first), Atlas space pinning, plain-words errors.

function env(over: Partial<Env> = {}): Env {
  return {
    AI: {
      run: async (model: string) => {
        if (model.includes("reranker"))
          return {
            response: [
              { id: 1, score: 0.9 },
              { id: 0, score: 0.1 },
            ],
          };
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
      put: async (k: string, v: string) => {
        kv.set(k, v);
      },
      list: async ({ prefix }: any) => ({
        keys: [...kv.keys()].filter((k) => k.startsWith(prefix)).map((name) => ({ name })),
      }),
    } as unknown as KVNamespace,
    ...over,
  });
  const queryEntries = () => [...kv.entries()].filter(([k]) => k.startsWith("query:")).map(([, v]) => JSON.parse(v));
  return { e, kv, queryEntries };
}

describe("ai-router", () => {
  it("health is open, routes need capability", async () => {
    expect((await worker.fetch(new Request("https://x/health"), env())).status).toBe(200);
    const denied = await worker.fetch(
      post("/decision", { state: "s", questions: { q: { type: "noul", instructions: "?" } } }, "narrow"),
      env(),
    );
    expect(denied.status).toBe(403);
    expect(((await denied.json()) as any).error.message).toContain("ai:decision");
  });

  it("extra scoped table unions without revoking the base table", async () => {
    const e = env({ AI_ROUTER_TOKENS_EXTRA: JSON.stringify({ enrich: ["ai:rerank", "ai:usage"] }) });
    // Scoped token: in-scope rerank + usage pass, admin refused.
    expect((await worker.fetch(post("/rerank", { query: "q", documents: ["a"] }, "enrich"), e)).status).toBe(200);
    expect((await worker.fetch(post("/usage", {}, "enrich"), e)).status).toBe(200);
    expect((await worker.fetch(post("/pool", {}, "enrich"), e)).status).toBe(403);
    expect(
      (
        await worker.fetch(
          post("/decision", { state: "s", questions: { q: { type: "noul", instructions: "?" } } }, "enrich"),
          e,
        )
      ).status,
    ).toBe(403);
    // Base table still works alongside the extra one.
    expect((await worker.fetch(post("/usage", {}, "good"), e)).status).toBe(200);
    // Extra-only deployment (no base table) also authorizes.
    const extraOnly = env({
      AI_ROUTER_TOKENS: undefined,
      AI_ROUTER_TOKENS_EXTRA: JSON.stringify({ enrich: ["ai:usage"] }),
    });
    expect((await worker.fetch(post("/usage", {}, "enrich"), extraOnly)).status).toBe(200);
  });

  it("rerank sorts by score via workers-ai first", async () => {
    const r = await worker.fetch(post("/rerank", { query: "q", documents: ["a", "b"] }), env());
    const j = (await r.json()) as any;
    expect(j.provider).toBe("workers-ai");
    expect(j.results[0].document).toBe("b");
  });

  it("decision returns typed answers", async () => {
    const r = await worker.fetch(
      post("/decision", { state: "down", questions: { urgent: { type: "noul", instructions: "urgent?" } } }),
      env(),
    );
    expect(((await r.json()) as any).answers.urgent.probability).toBe(0.8);
  });

  it("embed defaults to atlas space and refuses wrong-space vectors", async () => {
    const bad = env({
      SERVICE_TOKEN: "t",
      ACCESS_CLIENT_ID: "i",
      ACCESS_CLIENT_SECRET: "s",
    });
    const orig = globalThis.fetch;
    globalThis.fetch = async () =>
      new Response(JSON.stringify({ model: "other", dims: 3, vector: [1, 2, 3] }), { status: 200 });
    try {
      const r = await worker.fetch(post("/embed", { text: "hello" }), bad);
      expect(r.status).toBe(502);
      expect(((await r.json()) as any).error.message).toContain(ATLAS_MODEL);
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
        put: async (k: string, v: string) => {
          kv.set(k, v);
        },
        list: async ({ prefix }: any) => ({
          keys: [...kv.keys()].filter((k) => k.startsWith(prefix)).map((name) => ({ name })),
        }),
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
        put: async (k: string, v: string) => {
          kv.set(k, v);
        },
        list: async ({ prefix }: any) => ({
          keys: [...kv.keys()].filter((k) => k.startsWith(prefix)).map((name) => ({ name })),
        }),
      } as unknown as KVNamespace,
      ...over,
    });
    const ctx = {
      waitUntil: (p: Promise<unknown>) => {
        waits.push(p);
      },
    } as unknown as ExecutionContext;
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
    const r = (await (
      await worker.fetch(post("/embed", { text: "cloudflare worker dns deploy", space: "bge-m3" }), e, ctx)
    ).json()) as any;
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
    expect((deep.redaction as any).a.b.c.d.e.f).toEqual({ trimmed: [[0, 1]], originalLength: 1, kind: "depth" });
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
    const r = await worker.fetch(
      post(
        "/rerank",
        {
          query: "q".repeat(600),
          documents: ["a", "b"],
          api_key: "shh-secret",
        },
        "narrow",
      ),
      e,
    );
    expect(r.status).toBe(200);
    const { query_id } = (await r.json()) as any;
    const [entry] = queryEntries();
    expect(entry.id).toBe(query_id);
    expect(entry.meta.requestId).toBe(entry.id);
    expect(entry.meta.client).toEqual({ authMethod: "capability_bearer", scopes: ["ai:rerank"] });
    expect(entry.params.query).toHaveLength(512);
    expect(entry.params.api_key).toBe("[redacted]");
    expect(entry.meta.redaction.params.query).toEqual({ trimmed: [[512, 600]], originalLength: 600, kind: "string" });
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

describe("gcp gpu spend/pool policy", () => {
  // Oracle: Drew 2027-01-02 04:24 — off when no longer free, off
  // aggressively when other pool can handle or low activity, more
  // hours slightly over higher quality.
  const base = {
    freeRemainingUsd: 50,
    hourlyUsd: 0.5,
    nowMs: 1000,
    otherPoolCanHandle: false,
    idleMinutes: 0,
    idleOffMinutes: 10,
    queued: 1,
  };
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
    globalThis.fetch = async (url: any) =>
      String(url).includes("/rerank")
        ? new Response(JSON.stringify({ results: [{ index: 0, score: 1 }] }), { status: 200 })
        : new Response("{}", { status: 200 });
    try {
      const e = env({
        AI: {
          run: async () => {
            throw new Error("workers-ai down");
          },
        } as unknown as Ai,
        METER: {
          get: async (k: string) => kv.get(k) ?? null,
          put: async (k: string, v: string) => {
            kv.set(k, v);
          },
          list: async ({ prefix }: any) => ({
            keys: [...kv.keys()].filter((k) => k.startsWith(prefix)).map((name) => ({ name })),
          }),
        } as unknown as KVNamespace,
        GCP_GPU_ENDPOINT: "https://gpu.test",
        GCP_GPU_TOKEN: "t",
      });
      const r = await worker.fetch(post("/rerank", { query: "q", documents: ["a"] }), e);
      expect(((await r.json()) as any).provider).toBe("gcp-gpu");
      expect([...kv.values()].join(" ")).toContain("gpu.on");
    } finally {
      globalThis.fetch = orig;
    }
  });
});

describe("gcp gpu reality check", () => {
  it("no free GPU tier; hourly default is real L4 rate; health names blocker", async () => {
    const { FREE_TIERS, gpuModels } = await import("../src/index");
    expect(FREE_TIERS["gcp-gpu"].allowance).toContain("NO free GPU tier");
    expect(gpuModels(env())[0].hourly_usd).toBeCloseTo(1.05, 2);
    const h = (await (await worker.fetch(new Request("https://x/health"), env())).json()) as any;
    expect(h.gcp_gpu).toContain("not configured");
    expect(h.gemini).toBe("disabled");
  });
});

describe("gpu-tuning route + queries size (#37476)", () => {
  const get = (path: string, token = "good") =>
    new Request(`https://ai-router.test${path}`, { headers: { authorization: `Bearer ${token}` } });
  it("GET defaults, POST zero-billed does not raise threshold, persists + review date", async () => {
    const { e, kv } = kvEnv();
    const g = await worker.fetch(get("/gpu-tuning"), e);
    expect(g.status).toBe(200);
    expect(((await g.json()) as any).config.max_runtime_seconds).toBe(1800);
    const p = await worker.fetch(
      post("/gpu-tuning", {
        observations: { idle_billed_ratio: 0, queue_wait_p95_seconds: 0, utilization: 0 },
        reviewed: true,
      }),
      e,
    );
    const body = (await p.json()) as any;
    expect(body.zero_billed).toBe(true);
    expect(body.config.min_queue_to_start).toBe(10);
    expect(body.config.last_review_on).toBe(new Date().toISOString().slice(0, 10));
    expect(JSON.parse(kv.get("gpu:tuning")!).min_queue_to_start).toBe(10);
    expect([...kv.keys()].some((k) => k.startsWith("event:"))).toBe(true);
  });
  it("POST with billed activity tunes bounded, cap stays 1800; narrow token refused", async () => {
    const { e, kv } = kvEnv();
    kv.set("gpu:state", JSON.stringify({ on: false, month: new Date().toISOString().slice(0, 7), spend_month_usd: 5 }));
    const p = await worker.fetch(
      post("/gpu-tuning", {
        observations: { idle_billed_ratio: 0.9, queue_wait_p95_seconds: 0, utilization: 0.1 },
        reviewed: true,
      }),
      e,
    );
    const body = (await p.json()) as any;
    expect(body.config.min_queue_to_start).toBeGreaterThan(10);
    expect(body.config.max_runtime_seconds).toBeLessThanOrEqual(1800);
    expect((await worker.fetch(post("/gpu-tuning", { observations: {} }, "narrow"), e)).status).toBe(403);
    expect((await worker.fetch(post("/gpu-tuning", { observations: { utilization: 0 } }), e)).status).toBe(400);
  });
  it("/queries summary strips params/meta, full=1 keeps them, content-length exact", async () => {
    const { e, kv } = kvEnv();
    for (let i = 0; i < 20; i++)
      kv.set(
        `query:2027-01-02T00:00:${String(i).padStart(2, "0")}Z:${i}`,
        JSON.stringify({ id: String(i), params: "x".repeat(4000), meta: { a: 1 }, latency_ms: 1 }),
      );
    const r = await worker.fetch(get("/queries?limit=20"), e);
    const text = await r.text();
    expect(Number(r.headers.get("content-length"))).toBe(new TextEncoder().encode(text).byteLength);
    const body = JSON.parse(text);
    expect(body.queries).toHaveLength(20);
    expect(body.queries[0].params).toBeUndefined();
    expect(text.length).toBeLessThan(8192);
    const full = (await (await worker.fetch(get("/queries?limit=2&full=1"), e)).json()) as any;
    expect(full.queries[0].params.length).toBe(4000);
  });
});

describe("colab batch claim/complete", () => {
  // Oracle: README colab contract — queued target, lease claim,
  // hashed token, complete validates ids, sensitivity guard.
  it("submit colab -> claim -> complete -> retrieve", async () => {
    const { e } = kvEnv();
    const sub = await worker.fetch(
      post("/batch/submit", { target: "colab", items: [{ id: "a", kind: "embed", payload: { texts: ["x"] } }] }),
      e,
    );
    expect(sub.status).toBe(202);
    const { job_id, state } = (await sub.json()) as any;
    expect(state).toBe("held");
    // manual-trigger gate: unreleased job is not claimable
    expect(((await (await worker.fetch(post("/batch/claim", {}), e)).json()) as any).job).toBeNull();
    const rel = await worker.fetch(post(`/batch/${job_id}/release`, { released_by: "drew" }), e);
    expect(rel.status).toBe(200);
    expect(((await rel.json()) as any).state).toBe("queued");
    const claim = await worker.fetch(post("/batch/claim", { runner_id: "colab-1" }), e);
    const cj = (await claim.json()) as any;
    expect(cj.job.job_id).toBe(job_id);
    expect(cj.claim_token).toBeTruthy();
    // second claim: nothing left
    expect(((await (await worker.fetch(post("/batch/claim", {}), e)).json()) as any).job).toBeNull();
    // wrong token refused
    expect(
      (await worker.fetch(post(`/batch/${job_id}/complete`, { claim_token: "nope", results: { a: [1] } }), e)).status,
    ).toBe(409);
    const done = await worker.fetch(
      post(`/batch/${job_id}/complete`, { claim_token: cj.claim_token, results: { a: { vectors: [[0.1]] } } }),
      e,
    );
    expect(done.status).toBe(200);
    const got = (await (
      await worker.fetch(new Request(`https://x/batch/${job_id}`, { headers: { authorization: "Bearer good" } }), e)
    ).json()) as any;
    expect(got.state).toBe("done");
    expect(got.results.a.vectors).toEqual([[0.1]]);
    expect(got.claim_token_hash).toBeUndefined();
  });
  it("refuses sensitive colab items and unknown result ids", async () => {
    const { e } = kvEnv();
    expect(
      (
        await worker.fetch(
          post("/batch/submit", {
            target: "colab",
            items: [{ id: "a", kind: "embed", payload: { texts: ["x"], sensitivity: "local-only" } }],
          }),
          e,
        )
      ).status,
    ).toBe(400);
    const sub = await worker.fetch(
      post("/batch/submit", { target: "colab", items: [{ id: "a", kind: "decision", payload: {} }] }),
      e,
    );
    const { job_id } = (await sub.json()) as any;
    await worker.fetch(post(`/batch/${job_id}/release`, {}), e);
    const cj = (await (await worker.fetch(post("/batch/claim", {}), e)).json()) as any;
    expect(
      (await worker.fetch(post(`/batch/${job_id}/complete`, { claim_token: cj.claim_token, results: { z: 1 } }), e))
        .status,
    ).toBe(400);
    expect(
      (await worker.fetch(post(`/batch/${job_id}/complete`, { claim_token: cj.claim_token, results: {} }), e)).status,
    ).toBe(400);
  });

  it("ingests Atlas node summaries (KV fallback, validation, cap)", async () => {
    const { e, kv } = kvEnv();
    const node = {
      node_id: "code:pkgs/ai-router",
      node_kind: "dir",
      path: "pkgs/ai-router",
      sensitivity: "internal",
      summary: "AI router",
      classifications: [{ label: "worker", confidence: 0.9, source: "own" }],
      content_hash: "abc123",
      embedding: Array(768).fill(0.01),
    };
    const r = await worker.fetch(post("/atlas/node-summaries", { nodes: [node] }), e);
    expect(r.status).toBe(202);
    const body = (await r.json()) as any;
    expect(body.queued).toBe(1);
    expect(body.embeds_stored).toBe(1);
    expect([...kv.keys()].some((k) => k.startsWith("node-summary:"))).toBe(true);
    // bad sensitivity / wrong dims / missing cap refused
    expect(
      (await worker.fetch(post("/atlas/node-summaries", { nodes: [{ ...node, sensitivity: "bogus" }] }), e)).status,
    ).toBe(400);
    expect(
      (await worker.fetch(post("/atlas/node-summaries", { nodes: [{ ...node, embedding: [0.1] }] }), e)).status,
    ).toBe(400);
    expect((await worker.fetch(post("/atlas/node-summaries", { nodes: [node] }, "narrow"), e)).status).toBe(403);
  });
});

describe("search preprocess/rerank (Luna)", () => {
  it("preprocess pins gpt-6-luna low and validates labels", async () => {
    const orig = globalThis.fetch;
    let sent: any = null;
    globalThis.fetch = async (_url: any, init: any) => {
      sent = JSON.parse(init.body);
      return new Response(
        JSON.stringify({
          choices: [{ message: { content: '{"terms":["session"],"kind":"file","labels":["auth","bogus"]}' } }],
          usage: { prompt_tokens: 10, completion_tokens: 5 },
        }),
        { status: 200 },
      );
    };
    try {
      const e = env({ OPENAI_API_KEY: "k" });
      const r = await worker.fetch(post("/search/preprocess", { text: "login stuff" }), e);
      const j = (await r.json()) as any;
      expect(sent.model).toBe("gpt-6-luna");
      expect(sent.reasoning_effort).toBe("low");
      expect(j.provider).toBe("openai");
      expect(j.fallback).toBe(false);
      expect(j.labels).toEqual(["auth"]);
      expect(j.kind).toBe("file");
    } finally {
      globalThis.fetch = orig;
    }
  });

  it("preprocess falls back deterministically without a key", async () => {
    const r = await worker.fetch(
      post("/search/preprocess", { text: "where is the login certificate handling in files" }),
      env(),
    );
    const j = (await r.json()) as any;
    expect(j.provider).toBe("deterministic-fallback");
    expect(j.fallback).toBe(true);
    expect(j.kind).toBe("file");
    expect(new Set(j.labels)).toEqual(new Set(["auth", "pki"]));
  });

  it("rerank reorders ids, never filters, identity fallback", async () => {
    const orig = globalThis.fetch;
    globalThis.fetch = async () =>
      new Response(
        JSON.stringify({
          choices: [{ message: { content: '["c","a"]' } }],
          usage: { prompt_tokens: 10, completion_tokens: 3 },
        }),
        { status: 200 },
      );
    try {
      const docs = [
        { id: "a", summary: "one" },
        { id: "b", summary: "two" },
        { id: "c", summary: "three" },
      ];
      const r = await worker.fetch(
        post("/search/rerank", { query: "q", documents: docs }),
        env({ OPENAI_API_KEY: "k" }),
      );
      const j = (await r.json()) as any;
      expect(j.order).toEqual(["c", "a", "b"]); // missing id appended
      expect(j.fallback).toBe(false);
      const r2 = await worker.fetch(post("/search/rerank", { query: "q", documents: docs }), env());
      const j2 = (await r2.json()) as any;
      expect(j2.order).toEqual(["a", "b", "c"]);
      expect(j2.provider).toBe("deterministic-fallback");
    } finally {
      globalThis.fetch = orig;
    }
  });
});

// Oracle: DESIGN.md secret-trace rules (Drew 2027-01-02 11:57) — secret
// traces never carry plaintext to the normal table/queue; Drive drain gets
// the only full payload; fail closed with no secret sink; clearance pre-
// filter hides secret traces below secret clearance.
describe("search traces (secret routing)", () => {
  type TursoCall = { sql: string; args: any[] };
  function traceEnv(over: Partial<Env> = {}) {
    const kv = new Map<string, string>();
    const waits: Promise<unknown>[] = [];
    const calls: TursoCall[] = [];
    const e = env({
      METER: {
        get: async (k: string) => kv.get(k) ?? null,
        put: async (k: string, v: string) => {
          kv.set(k, v);
        },
        list: async ({ prefix }: any) => ({
          keys: [...kv.keys()].filter((k) => k.startsWith(prefix)).map((name) => ({ name })),
        }),
      } as unknown as KVNamespace,
      ...over,
    });
    const ctx = {
      waitUntil: (p: Promise<unknown>) => {
        waits.push(p);
      },
    } as unknown as ExecutionContext;
    return { e, kv, ctx, waits, calls };
  }

  it("normal rec -> normal table with payload; secret rec -> secret table without plaintext + Drive queue", async () => {
    const orig = globalThis.fetch;
    const { e, kv, calls } = traceEnv({ TURSO_ATLAS_TOKEN: "t" });
    globalThis.fetch = async (_url: any, init: any) => {
      const stmt = JSON.parse(init.body).requests[0].stmt;
      calls.push({ sql: stmt.sql, args: stmt.args.map((a: any) => a.value ?? null) });
      return new Response(JSON.stringify({ results: [{ type: "ok" }] }), { status: 200 });
    };
    try {
      const { storeSearchTrace } = await import("../src/index");
      const normal = await storeSearchTrace(e, {
        kind: "preprocess-luna",
        sensitivity: "internal",
        model: "gpt-6-luna",
        effort: "low",
        input: { text: "login files" },
        output: { terms: ["login"], kind: "file", labels: ["auth"] },
      });
      expect(normal.bucket).toBe("normal");
      expect(normal.stored).toBe(1);
      const normalInsert = calls.find((c) => c.sql.includes("INSERT OR REPLACE INTO search_traces VALUES"));
      expect(normalInsert?.args).toContain(JSON.stringify({ text: "login files" }));

      const secret = await storeSearchTrace(e, {
        kind: "rerank-luna",
        sensitivity: "secret",
        input: { query: "secret q" },
        output: { order: ["a"] },
      });
      expect(secret.bucket).toBe("secret");
      const secretInsert = calls.find((c) => c.sql.includes("INSERT OR REPLACE INTO search_traces_secret VALUES"));
      expect(secretInsert).toBeTruthy();
      // metadata + payload hash + embedding only: no input/output plaintext
      expect(secretInsert!.args.join("|")).not.toContain("secret q");
      expect(secretInsert!.args[7]).toMatch(/^[0-9a-f]{64}$/); // payload_hash, no plaintext
      // full payload, marked secret, only in the Drive drain queue
      const driveKey = `trace-secret-drive:${secretInsert!.args[0]}`;
      const drive = JSON.parse(kv.get(driveKey)!);
      expect(drive.bucket).toBe("secret");
      expect(drive.drive).toBe(true);
      expect(drive.input).toEqual({ query: "secret q" });
      expect([...kv.keys()].some((k) => k.startsWith("search-trace:"))).toBe(false);
    } finally {
      globalThis.fetch = orig;
    }
  });

  it("fails closed when no secret sink exists, never plaintext to normal keys", async () => {
    const orig = globalThis.fetch;
    try {
      globalThis.fetch = async () => new Response("{}", { status: 200 });
      const { storeSearchTrace } = await import("../src/index");
      const bare = env(); // no METER, no Turso
      const r = await storeSearchTrace(bare, {
        kind: "preprocess-luna",
        sensitivity: "local-only",
        input: { text: "local q" },
        output: { terms: ["local"] },
      });
      expect(r.bucket).toBe("secret");
      expect(r.stored).toBe(0);
      expect(r.queued).toBe(0);
    } finally {
      globalThis.fetch = orig;
    }
  });

  it("search handlers queue traces without blocking; secret bodies use only the secret keys", async () => {
    const orig = globalThis.fetch;
    globalThis.fetch = async () => new Response("nope", { status: 401 });
    try {
      const { e, kv, ctx, waits } = traceEnv();
      await worker.fetch(post("/search/preprocess", { text: "login files" }), e, ctx);
      await Promise.all(waits);
      const traces = [...kv.entries()].filter(([k]) => k.startsWith("search-trace:"));
      expect(traces.length).toBe(1);
      expect(JSON.parse(traces[0][1]).bucket).toBe("normal");

      const secretEnv = traceEnv();
      await worker.fetch(
        post("/search/rerank", { query: "q", documents: ["a"], sensitivity: "secret" }),
        secretEnv.e,
        secretEnv.ctx,
      );
      await Promise.all(secretEnv.waits);
      const drive = [...secretEnv.kv.entries()].filter(([k]) => k.startsWith("trace-secret-drive:"));
      expect(drive.length).toBe(1);
      expect(JSON.parse(drive[0][1]).sensitivity).toBe("secret");
      expect([...secretEnv.kv.keys()].some((k) => k.startsWith("search-trace:"))).toBe(false);
    } finally {
      globalThis.fetch = orig;
    }
  });
});

// Oracle: #37553 — one aggregated venues endpoint, all venues by
// default, RRF fusion, ubiquitous dampening, explicit not_wired,
// requestor primary pref, Luna fallback named, held queue gate.
describe("search venues aggregate (#37553)", () => {
  it("fuses client venue_hits, atlas/id errors named, graph client-supplied", async () => {
    const orig = globalThis.fetch;
    globalThis.fetch = async () => new Response("nope", { status: 502 });
    try {
      const r = await worker.fetch(
        post("/search/venues", {
          query: "license auth player",
          preprocess: false,
          requestor: { profile: { tz: "America/Chicago", location: "Osseo, WI" }, browser: { tz: "UTC" } },
          venue_hits: {
            graph: [{ id: "app1", title: "auth app", text: "license auth player activity" }],
            own: [{ id: "app1", title: "auth app", text: "license" }],
            peer_graph: [{ id: "doc1", title: "license doc", text: "license license" }],
          },
        }),
        env(),
      );
      const j = (await r.json()) as any;
      expect(r.status).toBe(200);
      expect(j.venues.id.status).toBe("error"); // door wired, upstream 502 named
      expect(j.venues.atlas.status).toBe("error");
      expect(j.venues.graph.status).toBe("client_supplied");
      expect(j.results[0].id).toBe("app1"); // discriminative terms beat ubiquitous license
      expect(j.results[0].venues).toEqual(expect.arrayContaining(["graph", "own_graph"]));
      expect(j.requestor.primary.tz).toBe("America/Chicago");
      expect(j.requestor.primary.tz_source).toBe("profile");
      expect(j.classification.requested_at_utc.dow_name).toBeTruthy();
    } finally {
      globalThis.fetch = orig;
    }
  });

  it("id + graph venues live over Turso content shard", async () => {
    const orig = globalThis.fetch;
    globalThis.fetch = async (url: any, init: any) => {
      const sql = JSON.parse(init.body).requests[0].stmt.sql as string;
      const rows = sql.includes("shared")
        ? [[{ value: "7" }, { value: "Auth App" }, { value: "app" }, { value: "license" }, { value: "42" }]]
        : [[{ value: "7" }, { value: "app" }, { value: "Auth App" }, { value: "99" }]];
      const cols = sql.includes("shared")
        ? ["entity_id", "canonical", "entity_type", "via", "shared"]
        : ["entity_id", "entity_type", "canonical", "mention_chunks"];
      return Response.json({
        results: [{ type: "ok", response: { result: { cols: cols.map((name) => ({ name })), rows } } }],
      });
    };
    try {
      const r = await worker.fetch(
        post("/search/venues", { query: "auth license", venues: ["id", "graph"], preprocess: false }),
        env({ TURSO_CONTENT_TOKEN: "test" }),
      );
      const j = (await r.json()) as any;
      expect(j.venues.id).toEqual({ status: "ok", hits: 1 });
      expect(j.venues.graph).toEqual({ status: "ok", hits: 1 });
      expect(j.results[0].id).toBe("entity:7");
      expect(j.results[0].venues).toEqual(expect.arrayContaining(["id", "graph"]));
    } finally {
      globalThis.fetch = orig;
    }
  });

  it("classifies datetime parts and queues heavy work held only", async () => {
    const { e, kv } = kvEnv();
    const r = await worker.fetch(
      post("/search/venues", {
        query: "deploys on 2027-01-02 13:45 saturday",
        venues: ["id"],
        preprocess: false,
        queue_heavy: true,
      }),
      e,
    );
    const j = (await r.json()) as any;
    expect(j.classification.type).toBe("datetime");
    for (const [k, v] of Object.entries({ year: 2027, month: 1, day: 2, hour: 13, minute: 45, dow_name: "saturday" }))
      expect(j.classification[k]).toBe(v);
    expect(j.queued.status).toBe("held");
    expect(j.queued.manual_release_required).toBe(true);
    const batch = [...kv.entries()].find(([k]) => k.startsWith("batch:"));
    expect(JSON.parse(batch![1]).state).toBe("held");
  });

  it("needs ai:decision and a query", async () => {
    expect((await worker.fetch(post("/search/venues", { query: "x" }, "narrow"), env())).status).toBe(403);
    expect((await worker.fetch(post("/search/venues", {}), env())).status).toBe(400);
  });
});

// Oracle: #37553 — streaming is the default client path (SSE stages in
// order, partial failure in-band), personalization is a distinct layer
// cached per user on top of the shared global cache, activity is public
// by default (private owner-only and excluded from global weights).
function parseSse(text: string): { event: string; data: any }[] {
  return text
    .split("\n\n")
    .filter(Boolean)
    .map((frame) => {
      const lines = frame.split("\n");
      return {
        event: lines.find((l) => l.startsWith("event: "))!.slice(7),
        data: JSON.parse(lines.find((l) => l.startsWith("data: "))!.slice(6)),
      };
    });
}
const sseReq = (body: unknown, token = "good") =>
  new Request("https://ai-router.test/search/venues/stream", {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify(body),
  });

describe("search streaming + personalization (#37553)", () => {
  it("SSE is default and emits start/preprocess/venue/global/personal/final", async () => {
    const r = await worker.fetch(sseReq({ query: "atlas", venues: ["own_graph"], preprocess: false }), env());
    expect(r.headers.get("content-type")).toContain("text/event-stream");
    const events = parseSse(await r.text());
    const names = events.map((e) => e.event);
    expect(names[0]).toBe("start");
    const vi = names.indexOf("venue");
    expect(vi).toBeGreaterThan(names.indexOf("preprocess"));
    expect(names.indexOf("global")).toBeGreaterThan(vi);
    expect(names.indexOf("personal")).toBeGreaterThan(names.indexOf("global"));
    expect(names.indexOf("final")).toBeGreaterThan(names.indexOf("personal"));
    const venue = events.find((e) => e.event === "venue")!.data;
    expect(venue.venue).toBe("own_graph");
    expect(venue.status.status).toBe("not_wired"); // partial/absent venue never kills stream
    const final = events.find((e) => e.event === "final")!.data;
    expect(final.cache).toEqual({ global: "bypass", personal: "bypass" }); // no METER: fail soft
    expect(final.results).toEqual([]);
  });

  it("Accept: text/event-stream streams, stream:false keeps JSON compat", async () => {
    const sse = await worker.fetch(
      new Request("https://ai-router.test/search/venues", {
        method: "POST",
        headers: { authorization: "Bearer good", "content-type": "application/json", accept: "text/event-stream" },
        body: JSON.stringify({ query: "atlas", venues: ["own_graph"], preprocess: false }),
      }),
      env(),
    );
    expect(sse.headers.get("content-type")).toContain("text/event-stream");
    expect(parseSse(await sse.text()).some((e) => e.event === "final")).toBe(true);
    const plain = await worker.fetch(
      new Request("https://ai-router.test/search/venues", {
        method: "POST",
        headers: { authorization: "Bearer good", "content-type": "application/json", accept: "text/event-stream" },
        body: JSON.stringify({ query: "atlas", venues: ["own_graph"], preprocess: false, stream: false }),
      }),
      env(),
    );
    expect(plain.headers.get("content-type")).toContain("application/json");
    const j = (await plain.json()) as any;
    for (const field of [
      "query",
      "intent",
      "classification",
      "requestor",
      "venues",
      "results",
      "preprocess",
      "rerank",
      "queued",
    ])
      expect(j).toHaveProperty(field);
  });

  it("personal boosts reorder only the personal stage; private activity stays out of global", async () => {
    const venueHits = {
      graph: [
        { id: "a", title: "alpha one", text: "alpha alpha" },
        { id: "b", title: "alpha two", text: "alpha alpha" },
      ],
    };
    const run = async (activity: any[]) => {
      const r = await worker.fetch(
        sseReq({
          query: "alpha",
          preprocess: false,
          venue_hits: venueHits,
          personalization: { activity, previous_result_ids: ["b"], clicked_ids: ["b"] },
        }),
        env(),
      );
      return parseSse(await r.text());
    };
    const priv = await run([{ item_id: "b", kind: "click", value: 1, visibility: "private" }]);
    const global = priv.find((e) => e.event === "global")!.data;
    const personal = priv.find((e) => e.event === "personal")!.data;
    expect(global.results[0].id).toBe("a"); // global weights exclude private
    expect(global.results.every((h: any) => !h.provenance.includes("global-usage"))).toBe(true);
    expect(personal.results[0].id).toBe("b"); // personal boost reorders on top
    expect(personal.results.find((h: any) => h.id === "b").provenance).toEqual(
      expect.arrayContaining(["click", "previous-search", "personal-history"]),
    );
    const pub = await run([{ item_id: "b", kind: "score", value: 999, visibility: "public" }]);
    const pubGlobal = pub.find((e) => e.event === "global")!.data;
    expect(pubGlobal.results[0].id).toBe("b"); // public activity feeds global weights
    expect(pubGlobal.results.find((h: any) => h.id === "b").provenance).toContain("global-usage");
  });

  it("global cache is shared; personal layer is separate and never leaks", async () => {
    const { e } = kvEnv({ TURSO_CONTENT_TOKEN: "test" });
    const orig = globalThis.fetch;
    globalThis.fetch = async () =>
      Response.json({
        results: [
          {
            type: "ok",
            response: {
              result: {
                cols: ["entity_id", "entity_type", "canonical", "mention_chunks"].map((name) => ({ name })),
                rows: [
                  [{ value: "1" }, { value: "app" }, { value: "Auth One" }, { value: "20" }],
                  [{ value: "2" }, { value: "app" }, { value: "Auth Two" }, { value: "10" }],
                ],
              },
            },
          },
        ],
      });
    try {
      const body = (user: string) => ({
        query: "auth",
        venues: ["id"],
        preprocess: false,
        user_id: user,
        personalization: user === "alice" ? { clicked_ids: ["entity:1"] } : undefined,
      });
      const r1 = await worker.fetch(post("/search/venues", body("alice")), e);
      const j1 = (await r1.json()) as any;
      expect(j1.cache).toEqual({ global: "miss", personal: "miss" });
      expect(j1.results.find((h: any) => h.id === "entity:1").provenance).toContain("click");
      const r2 = await worker.fetch(post("/search/venues", body("bob")), e);
      const j2 = (await r2.json()) as any;
      expect(j2.cache.global).toBe("hit"); // shared global entry reused
      expect(j2.cache.personal).toBe("miss"); // bob has his own layer
      expect(j2.results.every((h: any) => !h.provenance.includes("click"))).toBe(true); // no leak
      expect(j2.results.every((h: any) => !h.provenance.includes("personal-history"))).toBe(true);
    } finally {
      globalThis.fetch = orig;
    }
  });

  it("activity endpoint: public feeds global, private owner-only; leaderboard bounded", async () => {
    const { e } = kvEnv();
    const pub = (await (
      await worker.fetch(post("/search/activity", { user_id: "alice", item_id: "pub", kind: "click", value: 3 }), e)
    ).json()) as any;
    expect(pub.stored).toEqual({ global: true, personal: true });
    const priv = (await (
      await worker.fetch(
        post("/search/activity", {
          user_id: "alice",
          item_id: "secret",
          kind: "click",
          value: 99,
          visibility: "private",
        }),
        e,
      )
    ).json()) as any;
    expect(priv.visibility).toBe("private");
    expect(priv.stored).toEqual({ global: false, personal: true });
    const board = (await (
      await worker.fetch(
        new Request("https://ai-router.test/search/leaderboard?limit=5", {
          headers: { authorization: "Bearer good" },
        }),
        e,
      )
    ).json()) as any;
    expect(board.items.map((i: any) => i.id)).toContain("pub");
    expect(board.items.map((i: any) => i.id)).not.toContain("secret"); // private never global
    expect(board.items.length).toBeLessThanOrEqual(5);
    expect((await worker.fetch(post("/search/activity", { item_id: "x", kind: "click" }), env())).status).toBe(503);
    expect((await worker.fetch(post("/search/activity", { item_id: "x", kind: "nope" }), env())).status).toBe(400);
    expect((await worker.fetch(post("/search/activity", { item_id: "x", kind: "click" }, "narrow"), e)).status).toBe(
      403,
    );
  });

  it("pure helpers: decay, normalized weights, SSE framing", async () => {
    const mod = await import("../src/index");
    expect(mod.activityContribution("score", 999)).toBeGreaterThan(mod.activityContribution("view", 1));
    expect(mod.decayFactor(30 * 86400, 30 * 86400)).toBeCloseTo(0.5);
    expect(mod.normalizeWeightMap({ a: 2, b: 4 })).toEqual({ a: 0.5, b: 1 });
    expect(mod.sseFrame("start", { streaming: true })).toContain("event: start");
    expect(mod.sseFrame("start", { streaming: true }).endsWith("\n\n")).toBe(true);
    const k1 = await mod.venueCacheKeys({
      query: "A  b",
      venues: ["id"],
      limit: 20,
      weights: {},
      userId: "u1",
      previous: [],
      clicked: [],
      history: [],
    });
    const k2 = await mod.venueCacheKeys({
      query: "a b",
      venues: ["id"],
      limit: 20,
      weights: {},
      userId: "u2",
      previous: [],
      clicked: [],
      history: [],
    });
    expect(k1.globalKey).toBe(k2.globalKey);
    expect(k1.personalKey).not.toBe(k2.personalKey);
  });
});

describe("GET /api/doc (Launchpad doc viewer, #37583)", () => {
  // Oracle: launchpad/web/app.js maybeDocView contract — entries = dir,
  // else {text, license expr tree, source}; public repos only.
  const SHA = "a".repeat(40);
  const b64 = (s: string) => Buffer.from(s, "utf8").toString("base64");
  function mockGh() {
    const orig = globalThis.fetch;
    globalThis.fetch = (async (input: any) => {
      const u = String(input);
      const jsonRes = (data: unknown, status = 200) =>
        new Response(JSON.stringify(data), { status, headers: { "content-type": "application/json" } });
      if (u.includes("/commits/main")) return jsonRes({ sha: SHA });
      if (u.includes("/contents/docs/guide.md"))
        return jsonRes({ type: "file", path: "docs/guide.md", size: 9, encoding: "base64", content: b64("# Guide\n") });
      if (u.includes("/contents/docs"))
        return jsonRes([
          { name: "guide.md", path: "docs/guide.md", type: "file" },
          { name: "README.md", path: "docs/README.md", type: "file" },
          { name: "LICENSE-BlueOak-1.0.0", path: "docs/LICENSE-BlueOak-1.0.0", type: "file", download_url: "https://raw.test/docs/LICENSE" },
        ]);
      if (u.includes("/contents?") || u.endsWith("/contents"))
        return jsonRes([
          { name: "LICENSE-APACHE-2.0", path: "LICENSE-APACHE-2.0", type: "file", download_url: "https://raw.test/LICENSE-APACHE-2.0" },
          { name: "LICENSE-MIT", path: "LICENSE-MIT", type: "file", download_url: "https://raw.test/LICENSE-MIT" },
          { name: "README.md", path: "README.md", type: "file" },
        ]);
      if (u === "https://raw.test/LICENSE-APACHE-2.0")
        return new Response("Apache License, Version 2.0");
      if (u === "https://raw.test/LICENSE-MIT") return new Response("MIT License");
      if (u === "https://raw.test/docs/LICENSE") return new Response("Blue Oak Model License 1.0.0");
      return jsonRes({ message: "Not Found" }, 404);
    }) as typeof fetch;
    return () => {
      globalThis.fetch = orig;
    };
  }
  const get = (qs: string) => worker.fetch(new Request(`https://x/api/doc?${qs}`), env());

  it("file: resolves main to sha, text + AND license expr + blob source", async () => {
    const restore = mockGh();
    try {
      const r = await get("repo=developing-today/code&ref=main&path=docs/guide.md");
      expect(r.status).toBe(200);
      const j = (await r.json()) as any;
      expect(j.sha).toBe(SHA);
      expect(j.text).toContain("# Guide");
      expect(j.language).toBe("markdown");
      expect(j.source).toBe(`https://github.com/developing-today/code/blob/${SHA}/docs/guide.md`);
      expect(j.permalink).toBe(`/doc/developing-today/code/main/${SHA}/docs/guide.md`);
      expect(j.dynamic_main).toBe("/doc/developing-today/code/main/docs/guide.md");
      // Root Apache+MIT AND ancestor BlueOak, sorted.
      expect(j.license).toEqual([
        "and",
        [
          ["lic", "Apache-2.0"],
          ["lic", "BlueOak-1.0.0"],
          ["lic", "MIT"],
        ],
      ]);
    } finally {
      restore();
    }
  });

  it("dir: entries are full paths, readme named, no auth needed", async () => {
    const restore = mockGh();
    try {
      const r = await get("repo=developing-today/code&ref=main&path=docs");
      expect(r.status).toBe(200);
      const j = (await r.json()) as any;
      expect(j.entries).toContain("docs/guide.md");
      expect(j.readme).toBe("docs/README.md");
      expect(j.license[0]).toBe("and");
    } finally {
      restore();
    }
  });

  it("missing/private path is 404 JSON; traversal and bad repo are 400", async () => {
    const restore = mockGh();
    try {
      expect((await get("repo=developing-today/code&ref=main&path=nope.md")).status).toBe(404);
      expect((await get("repo=developing-today/code&ref=main&path=../secret")).status).toBe(400);
      expect((await get("repo=developing-today/code&ref=main&path=docs/../../etc")).status).toBe(400);
      expect((await get("repo=not-a-repo&ref=main&path=README.md")).status).toBe(400);
      expect((await get("repo=developing-today/code&ref=..%2Fevil&path=README.md")).status).toBe(400);
    } finally {
      restore();
    }
  });
});
