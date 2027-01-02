// Native MCPX adapter for the AI router (`ai.*`, #37170).
//
// Talks to the ai-router Worker over the `AI_ROUTER` service binding
// (preferred) or an `AI_ROUTER_BASE` origin fetch fallback, always with
// the `AI_ROUTER_TOKEN` bearer secret. Fails closed with
// `503 ai_unconfigured` when the token or both transports are absent.
// Argument sizes are bounded here (rerank ≤200 documents, embed ≤100
// texts, batch ≤500 items) so a granted client cannot push unbounded
// work at the pool; the router enforces the same caps. Every surfaced
// payload and error message is secret-scrubbed.

import {
  scrubJsonSecrets,
  scrubSecrets,
  type AdapterCallContext,
  type AdapterCallResult,
  type AdapterToolDefinition,
  type UpstreamEnvSecrets,
} from "./upstream-registry";

export const AI_SCOPES = ["ai:rerank", "ai:embed", "ai:decision", "ai:batch", "ai:usage", "ai:admin"] as const;
export type AiScope = (typeof AI_SCOPES)[number];

export interface AiAdapterEnv extends UpstreamEnvSecrets {
  AI_ROUTER?: { fetch: typeof fetch };
  AI_ROUTER_BASE?: string;
  AI_ROUTER_TOKEN?: string;
}

export const AI_TOOL_REQUIRED_SCOPES: Readonly<Record<string, AiScope>> = {
  "ai.rerank": "ai:rerank",
  "ai.embed": "ai:embed",
  "ai.decision": "ai:decision",
  "ai.batch_submit": "ai:batch",
  "ai.batch_retrieve": "ai:batch",
  "ai.usage": "ai:usage",
  "ai.pool": "ai:usage",
  "ai.pool_set": "ai:admin",
  "ai.providers": "ai:usage",
  "ai.queries": "ai:usage",
  "ai.events": "ai:usage",
};

export const AI_TOOL_DEFINITIONS: ReadonlyArray<AdapterToolDefinition> = [
  {
    name: "ai.rerank",
    description: "Rerank documents against a query through the AI router pool (free tier first, cost recorded).",
    inputSchema: {
      type: "object",
      properties: {
        query: { type: "string", minLength: 1 },
        documents: { type: "array", items: { type: "string" }, minItems: 1, maxItems: 200 },
        top_k: { type: "integer", minimum: 1, maximum: 200 },
      },
      required: ["query", "documents"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "ai.embed",
    description:
      "Embed text through the AI router. Default space matches stored Atlas vectors; other spaces are shadow/migration only.",
    inputSchema: {
      type: "object",
      properties: {
        text: { type: "string", minLength: 1 },
        texts: { type: "array", items: { type: "string" }, minItems: 1, maxItems: 100 },
        space: { type: "string" },
      },
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "ai.decision",
    description:
      "Ask typed decision questions about a state through the AI router pool (Clef/OpenCode/Groq/Jev/OpenAI/Anthropic; Gemini disabled).",
    inputSchema: {
      type: "object",
      properties: {
        state: {},
        questions: { type: "object" },
        quality: { type: "string", enum: ["fast", "precision"] },
      },
      required: ["state", "questions"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "ai.batch_submit",
    description: "Submit a batch of rerank/embed/decision items to the AI router; retrieve results later by job id.",
    inputSchema: {
      type: "object",
      properties: {
        items: { type: "array", items: { type: "object" }, minItems: 1, maxItems: 500 },
      },
      required: ["items"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "ai.batch_retrieve",
    description: "Retrieve an AI router batch job and its results by job id.",
    inputSchema: {
      type: "object",
      properties: { job_id: { type: "string", minLength: 1 } },
      required: ["job_id"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "ai.usage",
    description: "Show AI router usage today: per-provider spend, calls, cooldowns, free tiers.",
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
    readOnly: true,
  },
  {
    name: "ai.pool",
    description: "Show the AI router provider pool: enabled, favor ratio, mode, free tiers, caps.",
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
    readOnly: true,
  },
  {
    name: "ai.pool_set",
    description:
      "Change AI router pool entries (enabled/favor/mode per provider); changes notify the Live feed. Gemini stays disabled.",
    inputSchema: {
      type: "object",
      properties: { changes: { type: "object" } },
      required: ["changes"],
      additionalProperties: false,
    },
    readOnly: false,
  },
  {
    name: "ai.providers",
    description: "Check every AI provider: keyed, health, free-tier allowance and rollover period.",
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
    readOnly: true,
  },
  {
    name: "ai.queries",
    description: "List recent recorded AI router queries with provider, cost, and redacted parameters.",
    inputSchema: {
      type: "object",
      properties: { limit: { type: "integer", minimum: 1, maximum: 200 } },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "ai.events",
    description: "List recent AI pool events: free-tier rollovers, pool changes, cooldowns.",
    inputSchema: {
      type: "object",
      properties: { limit: { type: "integer", minimum: 1, maximum: 200 } },
      additionalProperties: false,
    },
    readOnly: true,
  },
];

export function isAiToolName(name: unknown): name is string {
  return typeof name === "string" && name.trim().toLowerCase().startsWith("ai.");
}

const invalid = (message: string): AdapterCallResult => ({
  ok: false,
  status: 400,
  error: "invalid_args",
  message,
});

function isRecord(v: unknown): v is Record<string, unknown> {
  return v !== null && typeof v === "object" && !Array.isArray(v);
}

function validLimit(args: Record<string, unknown>): number | null {
  const raw = args["limit"];
  if (raw === undefined) return 50;
  if (typeof raw !== "number" || !Number.isInteger(raw) || raw < 1 || raw > 200) return null;
  return raw;
}

/** Validate args and map a tool to its router route; null route = invalid. */
function routeFor(
  toolName: string,
  args: Record<string, unknown>,
): { path: string; method: string; body?: unknown } | AdapterCallResult {
  switch (toolName) {
    case "ai.rerank": {
      if (typeof args["query"] !== "string" || !args["query"].trim()) return invalid("ai.rerank needs a query");
      const docs = args["documents"];
      if (!Array.isArray(docs) || docs.length < 1 || docs.length > 200 || docs.some((d) => typeof d !== "string")) {
        return invalid("ai.rerank needs 1..200 documents (strings)");
      }
      const topK = args["top_k"];
      if (topK !== undefined && (typeof topK !== "number" || !Number.isInteger(topK) || topK < 1 || topK > 200)) {
        return invalid("ai.rerank top_k must be an integer 1..200");
      }
      return { path: "/rerank", method: "POST", body: args };
    }
    case "ai.embed": {
      const hasText = typeof args["text"] === "string" && args["text"].length > 0;
      const texts = args["texts"];
      const hasTexts =
        Array.isArray(texts) &&
        texts.length >= 1 &&
        texts.length <= 100 &&
        texts.every((t) => typeof t === "string" && t.length > 0);
      if (hasText === hasTexts) return invalid("ai.embed needs exactly one of text or texts (1..100 strings)");
      if (args["space"] !== undefined && typeof args["space"] !== "string") {
        return invalid("ai.embed space must be a string");
      }
      return { path: "/embed", method: "POST", body: args };
    }
    case "ai.decision": {
      if (args["state"] === undefined) return invalid("ai.decision needs a state");
      if (!isRecord(args["questions"]) || Object.keys(args["questions"]).length === 0) {
        return invalid("ai.decision needs at least one typed question");
      }
      const quality = args["quality"];
      if (quality !== undefined && quality !== "fast" && quality !== "precision") {
        return invalid('ai.decision quality must be "fast" or "precision"');
      }
      return { path: "/decision", method: "POST", body: args };
    }
    case "ai.batch_submit": {
      const items = args["items"];
      if (!Array.isArray(items) || items.length < 1 || items.length > 500 || items.some((i) => !isRecord(i))) {
        return invalid("ai.batch_submit needs 1..500 items {id, kind, payload}");
      }
      return { path: "/batch/submit", method: "POST", body: args };
    }
    case "ai.batch_retrieve": {
      const jobId = args["job_id"];
      if (typeof jobId !== "string" || !/^[\w-]{1,128}$/.test(jobId)) {
        return invalid("ai.batch_retrieve needs a job_id");
      }
      return { path: `/batch/${encodeURIComponent(jobId)}/retrieve`, method: "POST", body: {} };
    }
    case "ai.usage":
      return { path: "/usage", method: "POST", body: {} };
    case "ai.pool":
      return { path: "/pool", method: "GET" };
    case "ai.pool_set": {
      if (!isRecord(args["changes"]) || Object.keys(args["changes"]).length === 0) {
        return invalid("ai.pool_set needs a non-empty changes object keyed by provider");
      }
      return { path: "/pool", method: "POST", body: args["changes"] };
    }
    case "ai.providers":
      return { path: "/providers", method: "GET" };
    case "ai.queries": {
      const limit = validLimit(args);
      if (limit === null) return invalid("ai.queries limit must be an integer 1..200");
      return { path: `/queries?limit=${limit}`, method: "GET" };
    }
    case "ai.events": {
      const limit = validLimit(args);
      if (limit === null) return invalid("ai.events limit must be an integer 1..200");
      return { path: `/events?limit=${limit}`, method: "GET" };
    }
    default:
      return { ok: false, status: 404, error: "unknown_tool", message: `unknown AI tool: ${toolName}` };
  }
}

const AI_TIMEOUT_MS = 60_000;

export async function handleAiToolCall(
  toolName: string,
  args: Record<string, unknown>,
  env: unknown,
  context: AdapterCallContext,
): Promise<AdapterCallResult> {
  const aiEnv = (env ?? {}) as AiAdapterEnv;
  const requiredScope = AI_TOOL_REQUIRED_SCOPES[toolName];
  if (!requiredScope) {
    return { ok: false, status: 404, error: "unknown_tool", message: `unknown AI tool: ${toolName}` };
  }
  if (!context.grantedScopes.has(requiredScope) && !context.grantedScopes.has("*")) {
    return {
      ok: false,
      status: 403,
      error: "insufficient_scope",
      message: `tool ${toolName} requires ${requiredScope}`,
    };
  }
  const route = routeFor(toolName, args ?? {});
  if ("ok" in route) return route;

  const token = typeof aiEnv.AI_ROUTER_TOKEN === "string" ? aiEnv.AI_ROUTER_TOKEN.trim() : "";
  const binding = aiEnv.AI_ROUTER && typeof aiEnv.AI_ROUTER.fetch === "function" ? aiEnv.AI_ROUTER : undefined;
  let base = "";
  if (!binding && typeof aiEnv.AI_ROUTER_BASE === "string" && aiEnv.AI_ROUTER_BASE.trim()) {
    try {
      const parsed = new URL(aiEnv.AI_ROUTER_BASE.trim());
      if (parsed.protocol === "https:" || parsed.hostname === "localhost" || parsed.hostname === "127.0.0.1") {
        base = parsed.origin;
      }
    } catch {
      base = "";
    }
  }
  if (!token || (!binding && !base)) {
    return {
      ok: false,
      status: 503,
      error: "ai_unconfigured",
      message: "AI router binding/base and AI_ROUTER_TOKEN are not configured",
    };
  }

  const url = binding ? `https://ai-router.internal${route.path}` : `${base}${route.path}`;
  let resp: Response;
  try {
    const request = new Request(url, {
      method: route.method,
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      body: route.body === undefined ? undefined : JSON.stringify(route.body),
      signal: AbortSignal.timeout(AI_TIMEOUT_MS),
    });
    resp = binding ? await binding.fetch(request) : await fetch(request);
  } catch (e) {
    return {
      ok: false,
      status: 502,
      error: "ai_router_unavailable",
      message: scrubSecrets(`AI router request failed: ${e instanceof Error ? e.message : String(e)}`, aiEnv),
    };
  }
  const parsed = (await resp.json().catch(() => null)) as Record<string, unknown> | null;
  if (!resp.ok) {
    const detail =
      parsed && typeof parsed["error"] === "string"
        ? parsed["error"]
        : parsed && typeof parsed["message"] === "string"
          ? parsed["message"]
          : `AI router returned HTTP ${resp.status}`;
    return {
      ok: false,
      status: resp.status,
      error: "ai_router_error",
      message: scrubSecrets(detail, aiEnv),
    };
  }
  return { ok: true, data: scrubJsonSecrets(parsed ?? {}, aiEnv) };
}
