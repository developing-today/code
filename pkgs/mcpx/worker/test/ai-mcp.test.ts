import { describe, expect, it, vi } from "vitest";
import {
  AI_SCOPES,
  AI_TOOL_DEFINITIONS,
  AI_TOOL_REQUIRED_SCOPES,
  handleAiToolCall,
  isAiToolName,
  type AiAdapterEnv,
} from "../src/ai-mcp";
import { CONSENT_CATALOG, consentOffer, defaultSelection } from "../src/consent";
import { ALL_CANONICAL_SCOPES, UPSTREAM_REGISTRY, isValidCanonicalCapability } from "../src/upstream-registry";

// Oracle: the #37170 tool/scope table — 11 ai.* tools, 6 ai:* scopes,
// read-only exactly on batch_retrieve/usage/pool/providers/queries/events.
const EXPECTED: Record<string, { scope: string; readOnly: boolean }> = {
  "ai.rerank": { scope: "ai:rerank", readOnly: false },
  "ai.embed": { scope: "ai:embed", readOnly: false },
  "ai.decision": { scope: "ai:decision", readOnly: false },
  "ai.batch_submit": { scope: "ai:batch", readOnly: false },
  "ai.batch_retrieve": { scope: "ai:batch", readOnly: true },
  "ai.usage": { scope: "ai:usage", readOnly: true },
  "ai.pool": { scope: "ai:usage", readOnly: true },
  "ai.pool_set": { scope: "ai:admin", readOnly: false },
  "ai.providers": { scope: "ai:usage", readOnly: true },
  "ai.queries": { scope: "ai:usage", readOnly: true },
  "ai.events": { scope: "ai:usage", readOnly: true },
};

const ctx = (scopes: string[]) => ({
  clientId: "ai-test",
  ownerVerified: true,
  grantedScopes: new Set(scopes),
});

function recordingEnv(response: () => Response): {
  env: AiAdapterEnv;
  calls: Array<{ url: string; method: string; auth: string | null; body: string }>;
} {
  const calls: Array<{ url: string; method: string; auth: string | null; body: string }> = [];
  const env: AiAdapterEnv = {
    AI_ROUTER_TOKEN: "test-router-token-1234",
    AI_ROUTER: {
      fetch: async (input: RequestInfo | URL, init?: RequestInit) => {
        const req = input instanceof Request ? input : new Request(input, init);
        calls.push({
          url: req.url,
          method: req.method,
          auth: req.headers.get("authorization"),
          body: await req.clone().text(),
        });
        return response();
      },
    },
  };
  return { env, calls };
}

const okJson = (data: unknown) => () =>
  new Response(JSON.stringify(data), { status: 200, headers: { "content-type": "application/json" } });

describe("ai-mcp adapter (#37170)", () => {
  it("oracle: 11 tools, exact scopes/readOnly, plain descriptions ≤300 chars", () => {
    expect(AI_TOOL_DEFINITIONS.length).toBe(11);
    expect([...AI_SCOPES]).toEqual(["ai:rerank", "ai:embed", "ai:decision", "ai:batch", "ai:usage", "ai:admin"]);
    for (const def of AI_TOOL_DEFINITIONS) {
      expect(EXPECTED[def.name], def.name).toBeDefined();
      expect(AI_TOOL_REQUIRED_SCOPES[def.name]).toBe(EXPECTED[def.name].scope);
      expect(def.readOnly).toBe(EXPECTED[def.name].readOnly);
      expect(def.description.length).toBeGreaterThan(10);
      expect(def.description.length).toBeLessThanOrEqual(300);
    }
    expect(Object.keys(AI_TOOL_REQUIRED_SCOPES).sort()).toEqual(Object.keys(EXPECTED).sort());
    for (const scope of AI_SCOPES) expect(ALL_CANONICAL_SCOPES).toContain(scope);
    const entry = UPSTREAM_REGISTRY.find((e) => e.namespace === "ai");
    expect(entry?.prefix).toBe("ai.");
    expect([...(entry?.scopes ?? [])]).toEqual([...AI_SCOPES]);
    expect(isAiToolName("ai.rerank")).toBe(true);
    expect(isAiToolName("fleet.x")).toBe(false);
    expect(isValidCanonicalCapability("ai.rerank")).toBe(true);
    expect(isValidCanonicalCapability("ai")).toBe(false);
  });

  it("consent: ai tools catalogued, ai:admin full-only, read tools readonly level", () => {
    const aiTools = CONSENT_CATALOG.filter((t) => t.namespace === "ai");
    expect(aiTools.length).toBe(11);
    const offer = consentOffer(AI_SCOPES.join(" "), []);
    const readonly = defaultSelection(offer, "readonly");
    const standard = defaultSelection(offer, "standard");
    const full = defaultSelection(offer, "full");
    expect(readonly.has("ai.usage")).toBe(true);
    expect(readonly.has("ai.rerank")).toBe(false);
    expect(standard.has("ai.rerank")).toBe(true);
    expect(standard.has("ai.pool_set")).toBe(false);
    expect(full.has("ai.pool_set")).toBe(true);
  });

  it("dispatches each tool to its router route over the binding with the bearer", async () => {
    const { env, calls } = recordingEnv(okJson({ ok: true }));
    const cases: Array<[string, Record<string, unknown>, string, string]> = [
      ["ai.rerank", { query: "q", documents: ["a"] }, "POST", "/rerank"],
      ["ai.embed", { text: "hi" }, "POST", "/embed"],
      ["ai.decision", { state: {}, questions: { x: {} } }, "POST", "/decision"],
      ["ai.batch_submit", { items: [{ id: "1" }] }, "POST", "/batch/submit"],
      ["ai.batch_retrieve", { job_id: "job-1" }, "POST", "/batch/job-1/retrieve"],
      ["ai.usage", {}, "POST", "/usage"],
      ["ai.pool", {}, "GET", "/pool"],
      ["ai.pool_set", { changes: { cohere: { enabled: true } } }, "POST", "/pool"],
      ["ai.providers", {}, "GET", "/providers"],
      ["ai.queries", { limit: 5 }, "GET", "/queries?limit=5"],
      ["ai.events", {}, "GET", "/events?limit=50"],
    ];
    for (const [tool, args, method, path] of cases) {
      const res = await handleAiToolCall(tool, args, env, ctx([EXPECTED[tool].scope]));
      expect(res.ok, tool).toBe(true);
      const call = calls[calls.length - 1];
      expect(call.method, tool).toBe(method);
      expect(new URL(call.url).pathname + new URL(call.url).search, tool).toBe(path);
      expect(call.auth).toBe("Bearer test-router-token-1234");
    }
    // pool_set forwards the changes object itself, not the wrapper.
    const poolSet = calls.find((c) => c.method === "POST" && new URL(c.url).pathname === "/pool");
    expect(JSON.parse(poolSet!.body)).toEqual({ cohere: { enabled: true } });
  });

  it("scope gate: missing scope is 403 and never reaches the router", async () => {
    const { env, calls } = recordingEnv(okJson({}));
    const res = await handleAiToolCall("ai.pool_set", { changes: { cohere: {} } }, env, ctx(["ai:usage"]));
    expect(res).toMatchObject({ ok: false, status: 403, error: "insufficient_scope" });
    expect(calls.length).toBe(0);
    const unknown = await handleAiToolCall("ai.nope", {}, env, ctx([...AI_SCOPES]));
    expect(unknown).toMatchObject({ ok: false, status: 404, error: "unknown_tool" });
  });

  it("fail-closed 503 without token or transport; base fetch fallback works", async () => {
    const noToken = await handleAiToolCall("ai.usage", {}, { AI_ROUTER: { fetch } }, ctx(["ai:usage"]));
    expect(noToken).toMatchObject({ ok: false, status: 503, error: "ai_unconfigured" });
    const noTransport = await handleAiToolCall("ai.usage", {}, { AI_ROUTER_TOKEN: "tok-1234" }, ctx(["ai:usage"]));
    expect(noTransport).toMatchObject({ ok: false, status: 503, error: "ai_unconfigured" });
    const badBase = await handleAiToolCall(
      "ai.usage",
      {},
      { AI_ROUTER_TOKEN: "tok-1234", AI_ROUTER_BASE: "http://evil.example" },
      ctx(["ai:usage"]),
    );
    expect(badBase).toMatchObject({ ok: false, status: 503, error: "ai_unconfigured" });

    const fetchSpy = vi.fn(
      async (_input: RequestInfo | URL) => new Response(JSON.stringify({ day: "today" }), { status: 200 }),
    );
    vi.stubGlobal("fetch", fetchSpy);
    try {
      const res = await handleAiToolCall(
        "ai.usage",
        {},
        { AI_ROUTER_TOKEN: "tok-1234", AI_ROUTER_BASE: "https://ai-router.example" },
        ctx(["ai:usage"]),
      );
      expect(res).toEqual({ ok: true, data: { day: "today" } });
      const req = fetchSpy.mock.calls[0][0] as unknown as Request;
      expect(req.url).toBe("https://ai-router.example/usage");
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("arg bounds: rerank ≤200, embed ≤100, batch ≤500, shapes checked", async () => {
    const { env, calls } = recordingEnv(okJson({}));
    const bad: Array<[string, Record<string, unknown>, string]> = [
      ["ai.rerank", { query: "q", documents: Array(201).fill("d") }, "ai:rerank"],
      ["ai.rerank", { documents: ["d"] }, "ai:rerank"],
      ["ai.embed", { texts: Array(101).fill("t") }, "ai:embed"],
      ["ai.embed", { text: "a", texts: ["b"] }, "ai:embed"],
      ["ai.embed", {}, "ai:embed"],
      ["ai.decision", { state: {}, questions: {} }, "ai:decision"],
      ["ai.decision", { state: {}, questions: { x: {} }, quality: "turbo" }, "ai:decision"],
      ["ai.batch_submit", { items: Array(501).fill({}) }, "ai:batch"],
      ["ai.batch_submit", { items: [] }, "ai:batch"],
      ["ai.batch_retrieve", { job_id: "../escape" }, "ai:batch"],
      ["ai.pool_set", { changes: {} }, "ai:admin"],
      ["ai.queries", { limit: 201 }, "ai:usage"],
      ["ai.events", { limit: 0 }, "ai:usage"],
    ];
    for (const [tool, args, scope] of bad) {
      const res = await handleAiToolCall(tool, args, env, ctx([scope]));
      expect(res, tool).toMatchObject({ ok: false, status: 400, error: "invalid_args" });
    }
    expect(calls.length).toBe(0);
    // Boundary values pass.
    for (const [tool, args, scope] of [
      ["ai.rerank", { query: "q", documents: Array(200).fill("d") }, "ai:rerank"],
      ["ai.embed", { texts: Array(100).fill("t") }, "ai:embed"],
      ["ai.batch_submit", { items: Array(500).fill({}) }, "ai:batch"],
    ] as Array<[string, Record<string, unknown>, string]>) {
      const res = await handleAiToolCall(tool, args, env, ctx([scope]));
      expect(res.ok, tool).toBe(true);
    }
  });

  it("scrubs the router token from data and error messages", async () => {
    const leaky = recordingEnv(okJson({ note: "token is test-router-token-1234" }));
    const res = await handleAiToolCall("ai.usage", {}, leaky.env, ctx(["ai:usage"]));
    expect(JSON.stringify(res)).not.toContain("test-router-token-1234");
    expect(JSON.stringify(res)).toContain("[REDACTED]");

    const failing = recordingEnv(
      () => new Response(JSON.stringify({ error: "bad test-router-token-1234" }), { status: 403 }),
    );
    const err = await handleAiToolCall("ai.usage", {}, failing.env, ctx(["ai:usage"]));
    expect(err).toMatchObject({ ok: false, status: 403, error: "ai_router_error" });
    expect(JSON.stringify(err)).not.toContain("test-router-token-1234");

    const down: AiAdapterEnv = {
      AI_ROUTER_TOKEN: "test-router-token-1234",
      AI_ROUTER: {
        fetch: async () => {
          throw new Error("connect failed for test-router-token-1234");
        },
      },
    };
    const unavailable = await handleAiToolCall("ai.usage", {}, down, ctx(["ai:usage"]));
    expect(unavailable).toMatchObject({ ok: false, status: 502, error: "ai_router_unavailable" });
    expect(JSON.stringify(unavailable)).not.toContain("test-router-token-1234");
  });
});
