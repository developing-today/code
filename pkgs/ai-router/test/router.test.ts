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
