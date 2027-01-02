/**
 * ai-router — one Worker API papering over rerank / embed / decision
 * providers, choosing automatically: free tier first, then cheapest
 * quality-passing, falling back on rate limit / error / spend cap.
 *
 * Drew's order 2027-01-02; census prices (per 1M tokens):
 *   rerank   Workers AI bge-reranker-base $0.003 · Voyage rerank $0.02
 *   embed    Workers AI bge-m3 $0.012 · Voyage $0.02 (200M free pool)
 *   decision Clef-flash $0.038 · Jev $0.042 · Gemini/OpenAI $0.10
 * Workers AI carries 10,000 free Neurons/day, so it leads every pool.
 *
 * EMBEDDING SPACE RULE: a query vector is only comparable with stored
 * vectors from the SAME model/space. Atlas is pinned to
 * Snowflake/snowflake-arctic-embed-m-v2.0 (768d, space.ts in
 * pkgs/atlas-search/worker), so /embed defaults to space "atlas" and
 * routes to the fleet search service that owns that pinned session.
 * Alternate spaces (bge-m3, voyage) are explicit opt-in for shadow
 * A/B or a migration re-embed — never silently substituted, and a
 * fallback NEVER crosses spaces.
 *
 * Auth: bearer tokens with capabilities, like Developing MCP tools.
 * Secret AI_ROUTER_TOKENS is JSON: {"<token>": ["ai:rerank", ...]}.
 * A token with "ai:*" holds all three. No tokens configured = closed.
 *
 * Metering/spend caps: per-provider daily counters in KV (approx —
 * KV is eventually consistent; caps are guardrails, not billing).
 * Env DAILY_CAP_USD (default 1) caps estimated paid spend per
 * provider per UTC day; free-tier usage is metered separately.
 * A 429 puts the provider in KV cooldown and the pool moves on.
 */

export interface Env {
  AI: Ai;
  METER?: KVNamespace;
  AI_ROUTER_TOKENS?: string;
  VOYAGE_API_KEY?: string;
  GEMINI_API_KEY?: string;
  OPENAI_API_KEY?: string;
  // Atlas pinned-space embed door (fleet search service).
  SERVICE_BASE?: string;
  SERVICE_TOKEN?: string;
  ACCESS_CLIENT_ID?: string;
  ACCESS_CLIENT_SECRET?: string;
  DAILY_CAP_USD?: string;
  VERSION?: string;
}

export const ATLAS_MODEL = "Snowflake/snowflake-arctic-embed-m-v2.0";
export const ATLAS_DIMS = 768;

type Cap = "ai:rerank" | "ai:embed" | "ai:decision";
type Provider = "workers-ai" | "voyage" | "gemini" | "openai" | "atlas-service";

/** USD per 1M input tokens, census 2027-01-02. */
const PRICE: Record<string, number> = {
  "workers-ai:rerank": 0.003,
  "voyage:rerank": 0.02,
  "workers-ai:embed": 0.012,
  "voyage:embed": 0.02,
  "workers-ai:decision": 0.038,
  "gemini:decision": 0.1,
  "openai:decision": 0.1,
  "atlas-service:embed": 0,
};

const estTokens = (s: string) => Math.max(1, Math.ceil(s.length / 4));
const today = () => new Date().toISOString().slice(0, 10);

function json(data: unknown, status = 200): Response {
  return new Response(JSON.stringify(data), {
    status,
    headers: { "content-type": "application/json" },
  });
}
const err = (status: number, message: string) => json({ error: { message } }, status);

// --- auth -------------------------------------------------------------------

async function sha(s: string): Promise<Uint8Array> {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(s)));
}
async function tokenEq(a: string, b: string): Promise<boolean> {
  const [x, y] = await Promise.all([sha(a), sha(b)]);
  let d = 0;
  for (let i = 0; i < x.length; i++) d |= x[i] ^ y[i];
  return d === 0;
}

export async function authorized(env: Env, req: Request, cap: Cap): Promise<boolean> {
  if (!env.AI_ROUTER_TOKENS) return false;
  const given = req.headers.get("authorization")?.replace(/^Bearer\s+/i, "").trim();
  if (!given) return false;
  let table: Record<string, string[]>;
  try {
    table = JSON.parse(env.AI_ROUTER_TOKENS) as Record<string, string[]>;
  } catch {
    return false;
  }
  for (const [token, caps] of Object.entries(table)) {
    if (await tokenEq(given, token)) return caps.includes(cap) || caps.includes("ai:*");
  }
  return false;
}

// --- metering / caps / cooldown ---------------------------------------------

async function meterGet(env: Env, key: string): Promise<number> {
  if (!env.METER) return 0;
  const v = await env.METER.get(key);
  return v ? Number(v) || 0 : 0;
}
async function meterAdd(env: Env, key: string, delta: number): Promise<void> {
  if (!env.METER) return;
  const cur = await meterGet(env, key);
  await env.METER.put(key, String(cur + delta), { expirationTtl: 60 * 60 * 48 });
}

export function capUsd(env: Env): number {
  const n = Number(env.DAILY_CAP_USD ?? "1");
  return Number.isFinite(n) && n >= 0 ? n : 1;
}

/** True when this provider may serve: not cooling down, under cap. */
async function providerOpen(env: Env, provider: Provider, kind: string, tokens: number): Promise<boolean> {
  if (env.METER && (await env.METER.get(`cooldown:${provider}`))) return false;
  const spent = await meterGet(env, `spend:${today()}:${provider}`);
  const est = (tokens / 1_000_000) * (PRICE[`${provider}:${kind}`] ?? 0);
  return spent + est <= capUsd(env);
}

async function recordUse(env: Env, provider: Provider, kind: string, tokens: number): Promise<number> {
  const est = (tokens / 1_000_000) * (PRICE[`${provider}:${kind}`] ?? 0);
  await meterAdd(env, `spend:${today()}:${provider}`, est);
  await meterAdd(env, `tokens:${today()}:${provider}:${kind}`, tokens);
  await meterAdd(env, `calls:${today()}:${provider}:${kind}`, 1);
  return est;
}

async function cooldown(env: Env, provider: Provider): Promise<void> {
  if (env.METER) await env.METER.put(`cooldown:${provider}`, "1", { expirationTtl: 300 });
}

class ProviderError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

/**
 * Run a pool in order: skip closed providers, fall through on
 * rate-limit/error, return first success with routing metadata.
 */
async function pool<T>(
  env: Env,
  kind: string,
  tokens: number,
  attempts: { provider: Provider; run: () => Promise<T> }[],
): Promise<{ value: T; provider: Provider; tried: string[] }> {
  const tried: string[] = [];
  let last: Error | null = null;
  for (const a of attempts) {
    if (!(await providerOpen(env, a.provider, kind, tokens))) {
      tried.push(`${a.provider}:skipped(cap-or-cooldown)`);
      continue;
    }
    try {
      const value = await a.run();
      tried.push(`${a.provider}:ok`);
      return { value, provider: a.provider, tried };
    } catch (e) {
      last = e as Error;
      const status = e instanceof ProviderError ? e.status : 0;
      tried.push(`${a.provider}:failed(${status || "error"})`);
      if (status === 429) await cooldown(env, a.provider);
    }
  }
  throw new ProviderError(502, `all ${kind} providers unavailable (${tried.join(", ")}): ${last?.message ?? "none configured"}`);
}

// --- rerank -------------------------------------------------------------------

async function rerankWorkersAi(env: Env, query: string, docs: string[]): Promise<{ index: number; score: number }[]> {
  const r = (await env.AI.run("@cf/baai/bge-reranker-base" as never, {
    query,
    contexts: docs.map((text) => ({ text })),
    top_k: docs.length,
  } as never)) as { response?: { id: number; score: number }[] };
  if (!r.response) throw new ProviderError(502, "workers-ai rerank returned no scores");
  return r.response.map((x) => ({ index: x.id, score: x.score })).sort((a, b) => b.score - a.score);
}

async function rerankVoyage(env: Env, query: string, docs: string[]): Promise<{ index: number; score: number }[]> {
  const resp = await fetch("https://api.voyageai.com/v1/rerank", {
    method: "POST",
    headers: { "content-type": "application/json", authorization: `Bearer ${env.VOYAGE_API_KEY}` },
    body: JSON.stringify({ query, documents: docs, model: "rerank-3-lite" }),
  });
  if (!resp.ok) throw new ProviderError(resp.status, `voyage rerank HTTP ${resp.status}`);
  const r = (await resp.json()) as { data?: { index: number; relevance_score: number }[] };
  if (!r.data) throw new ProviderError(502, "voyage rerank returned no data");
  return r.data.map((x) => ({ index: x.index, score: x.relevance_score })).sort((a, b) => b.score - a.score);
}

// --- embed --------------------------------------------------------------------

async function embedAtlas(env: Env, texts: string[]): Promise<number[][]> {
  if (!env.SERVICE_TOKEN || !env.ACCESS_CLIENT_ID || !env.ACCESS_CLIENT_SECRET) {
    throw new ProviderError(503, "atlas embed door is not configured on this Worker");
  }
  const base = env.SERVICE_BASE ?? "https://atlas-search.security.cab";
  const out: number[][] = [];
  for (const query of texts) {
    const resp = await fetch(`${base}/v1/embed`, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        authorization: `Bearer ${env.SERVICE_TOKEN}`,
        "CF-Access-Client-Id": env.ACCESS_CLIENT_ID,
        "CF-Access-Client-Secret": env.ACCESS_CLIENT_SECRET,
      },
      body: JSON.stringify({ query }),
    });
    if (!resp.ok) throw new ProviderError(resp.status, `atlas embed HTTP ${resp.status}`);
    const r = (await resp.json()) as { model?: string; dims?: number; vector?: number[] };
    // Space enforcement: never serve a vector from another space.
    if (r.model !== ATLAS_MODEL || r.dims !== ATLAS_DIMS || r.vector?.length !== ATLAS_DIMS) {
      throw new ProviderError(502, `atlas embed returned wrong space (${r.model}/${r.dims}), expected ${ATLAS_MODEL}/${ATLAS_DIMS}`);
    }
    out.push(r.vector);
  }
  return out;
}

async function embedWorkersAi(env: Env, texts: string[]): Promise<number[][]> {
  const r = (await env.AI.run("@cf/baai/bge-m3" as never, { text: texts } as never)) as { data?: number[][] };
  if (!r.data?.length) throw new ProviderError(502, "workers-ai embed returned no vectors");
  return r.data;
}

async function embedVoyage(env: Env, texts: string[]): Promise<number[][]> {
  const resp = await fetch("https://api.voyageai.com/v1/embeddings", {
    method: "POST",
    headers: { "content-type": "application/json", authorization: `Bearer ${env.VOYAGE_API_KEY}` },
    body: JSON.stringify({ input: texts, model: "voyage-4-lite" }),
  });
  if (!resp.ok) throw new ProviderError(resp.status, `voyage embed HTTP ${resp.status}`);
  const r = (await resp.json()) as { data?: { embedding: number[] }[] };
  if (!r.data?.length) throw new ProviderError(502, "voyage embed returned no vectors");
  return r.data.map((x) => x.embedding);
}

// --- decision -----------------------------------------------------------------

export interface DecisionBody {
  state: unknown;
  questions: Record<string, { type: string; instructions: string; criteria?: unknown }>;
  quality?: "fast" | "precision";
}

async function decisionClef(env: Env, body: DecisionBody, model: "clef-flash" | "clef"): Promise<unknown> {
  const r = (await env.AI.run(`@cf/cloudflare/${model}` as never, {
    model,
    state: body.state,
    questions: body.questions,
  } as never)) as { answers?: unknown };
  if (!r.answers) throw new ProviderError(502, `${model} returned no answers`);
  return r.answers;
}

/** LLM fallback: same typed questions, JSON answers requested. */
async function decisionGemini(env: Env, body: DecisionBody): Promise<unknown> {
  const prompt =
    `State: ${JSON.stringify(body.state)}\nQuestions: ${JSON.stringify(body.questions)}\n` +
    `Answer each question as JSON only: {"answers": {"<id>": {"choice": "<option or null>", "probability": <0..1>}}}. ` +
    `For noul questions probability is P(yes); for score, choice is the level label.`;
  const resp = await fetch(
    "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash-lite:generateContent",
    {
      method: "POST",
      headers: { "content-type": "application/json", "x-goog-api-key": env.GEMINI_API_KEY ?? "" },
      body: JSON.stringify({
        contents: [{ parts: [{ text: prompt }] }],
        generationConfig: { responseMimeType: "application/json" },
      }),
    },
  );
  if (!resp.ok) throw new ProviderError(resp.status, `gemini decision HTTP ${resp.status}`);
  const r = (await resp.json()) as { candidates?: { content?: { parts?: { text?: string }[] } }[] };
  const text = r.candidates?.[0]?.content?.parts?.[0]?.text;
  if (!text) throw new ProviderError(502, "gemini decision returned no text");
  return (JSON.parse(text) as { answers?: unknown }).answers ?? JSON.parse(text);
}

// --- routes -------------------------------------------------------------------

async function bodyJson(req: Request): Promise<Record<string, unknown>> {
  try {
    const v = (await req.json()) as unknown;
    if (typeof v !== "object" || v === null) throw new Error("not object");
    return v as Record<string, unknown>;
  } catch {
    throw new ProviderError(400, "request body must be a JSON object");
  }
}

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const url = new URL(req.url);
    const path = url.pathname.replace(/\/$/, "") || "/";

    if (path === "/health" || path === "/version") {
      return json({ ok: true, service: "ai-router", version: env.VERSION ?? "unknown" });
    }
    if (req.method !== "POST") return err(405, "use POST /rerank, /embed, or /decision");

    try {
      if (path === "/rerank") {
        if (!(await authorized(env, req, "ai:rerank"))) return err(403, "this token does not hold the ai:rerank capability");
        const b = await bodyJson(req);
        const query = String(b.query ?? "");
        const docs = Array.isArray(b.documents) ? b.documents.map(String) : [];
        if (!query || !docs.length) return err(400, "rerank needs a query and at least one document");
        if (docs.length > 200) return err(400, "rerank takes at most 200 documents");
        const tokens = estTokens(query + docs.join(" "));
        const attempts = [
          { provider: "workers-ai" as Provider, run: () => rerankWorkersAi(env, query, docs) },
          ...(env.VOYAGE_API_KEY
            ? [{ provider: "voyage" as Provider, run: () => rerankVoyage(env, query, docs) }]
            : []),
        ];
        const { value, provider, tried } = await pool(env, "rerank", tokens, attempts);
        const est = await recordUse(env, provider, "rerank", tokens);
        const topK = typeof b.top_k === "number" ? Math.max(1, Math.min(docs.length, b.top_k)) : docs.length;
        return json({
          results: value.slice(0, topK).map((r) => ({ index: r.index, score: r.score, document: docs[r.index] })),
          provider,
          model: provider === "workers-ai" ? "@cf/baai/bge-reranker-base" : "rerank-3-lite",
          routing: tried,
          estimated_cost_usd: est,
        });
      }

      if (path === "/embed") {
        if (!(await authorized(env, req, "ai:embed"))) return err(403, "this token does not hold the ai:embed capability");
        const b = await bodyJson(req);
        const texts = Array.isArray(b.texts) ? b.texts.map(String) : b.text ? [String(b.text)] : [];
        if (!texts.length) return err(400, "embed needs text or texts");
        if (texts.length > 100) return err(400, "embed takes at most 100 texts");
        // Default space is Atlas's pinned space. Alternate spaces are
        // explicit shadow/migration opt-ins; pools never cross spaces.
        const space = String(b.space ?? "atlas");
        const tokens = estTokens(texts.join(" "));
        let attempts: { provider: Provider; run: () => Promise<number[][]> }[];
        let model: string;
        if (space === "atlas") {
          attempts = [{ provider: "atlas-service", run: () => embedAtlas(env, texts) }];
          model = ATLAS_MODEL;
        } else if (space === "bge-m3") {
          attempts = [{ provider: "workers-ai", run: () => embedWorkersAi(env, texts) }];
          model = "@cf/baai/bge-m3";
        } else if (space === "voyage") {
          if (!env.VOYAGE_API_KEY) return err(503, "voyage embed space is not configured (no key)");
          attempts = [{ provider: "voyage", run: () => embedVoyage(env, texts) }];
          model = "voyage-4-lite";
        } else {
          return err(400, `unknown embed space "${space}": use "atlas" (default, matches stored Atlas vectors), "bge-m3", or "voyage" for shadow/migration only`);
        }
        const { value, provider, tried } = await pool(env, "embed", tokens, attempts);
        const est = await recordUse(env, provider, "embed", tokens);
        return json({
          space,
          model,
          dims: value[0]?.length ?? 0,
          vectors: value,
          provider,
          routing: tried,
          estimated_cost_usd: est,
          warning:
            space === "atlas"
              ? undefined
              : "this space does not match stored Atlas vectors; use for shadow A/B or migration re-embed only",
        });
      }

      if (path === "/decision") {
        if (!(await authorized(env, req, "ai:decision"))) return err(403, "this token does not hold the ai:decision capability");
        const b = (await bodyJson(req)) as unknown as DecisionBody;
        if (b.state === undefined || !b.questions || !Object.keys(b.questions).length) {
          return err(400, "decision needs a state and at least one typed question");
        }
        const tokens = estTokens(JSON.stringify(b.state) + JSON.stringify(b.questions));
        const first = b.quality === "precision" ? "clef" : "clef-flash";
        const second = first === "clef" ? "clef-flash" : "clef";
        const attempts = [
          { provider: "workers-ai" as Provider, run: () => decisionClef(env, b, first as "clef" | "clef-flash") },
          { provider: "workers-ai" as Provider, run: () => decisionClef(env, b, second as "clef" | "clef-flash") },
          ...(env.GEMINI_API_KEY
            ? [{ provider: "gemini" as Provider, run: () => decisionGemini(env, b) }]
            : []),
        ];
        const { value, provider, tried } = await pool(env, "decision", tokens, attempts);
        const est = await recordUse(env, provider, "decision", tokens);
        return json({ answers: value, provider, routing: tried, estimated_cost_usd: est });
      }

      if (path === "/usage") {
        if (!(await authorized(env, req, "ai:rerank"))) return err(403, "this token does not hold a capability for usage");
        const day = today();
        const providers: Provider[] = ["workers-ai", "voyage", "gemini", "openai", "atlas-service"];
        const out: Record<string, unknown> = {};
        for (const p of providers) {
          out[p] = {
            estimated_spend_usd: await meterGet(env, `spend:${day}:${p}`),
            cooling_down: env.METER ? Boolean(await env.METER.get(`cooldown:${p}`)) : false,
          };
        }
        return json({ day, daily_cap_usd_per_provider: capUsd(env), providers: out });
      }

      return err(404, "routes: POST /rerank, POST /embed, POST /decision, POST /usage, GET /health");
    } catch (e) {
      const status = e instanceof ProviderError ? e.status : 500;
      return err(status, e instanceof Error ? e.message : String(e));
    }
  },
};
