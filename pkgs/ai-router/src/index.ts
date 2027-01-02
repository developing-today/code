/**
 * ai-router — one Worker API papering over rerank / embed / decision
 * providers, choosing automatically from a configurable pool:
 * free tier first, favor ratio, then cheapest quality-passing,
 * falling back on rate limit / error / spend cap / disabled.
 *
 * Drew's orders 2027-01-02 (03:24): wire Cohere, Gemini, Jev,
 * ChatGPT/OpenAI, Anthropic, OpenCode free tier using each account;
 * Gemini DISABLED in routing (setup left, never selected unless
 * GEMINI_ENABLED=1 and pool enables it); automatic cost calculation
 * per query; Cloudflare-based checks where an API makes it possible;
 * all free tiers wired; Live-feed notifications on free-tier
 * rollover (daily/weekly/monthly) and pool mode/favor/enable changes;
 * every query recorded (redacted); APIs exposed as Developing MCP
 * tools (hosted catalog proxies here).
 *
 * GCP GPU policy (Drew 2027-01-02 04:24): watch spend; turn OFF
 * when no longer free (credit exhausted/expired or next hour would
 * exceed it); turn off aggressively when another pool can handle
 * the work or activity is low (GPU is overflow only, idle-off in
 * minutes, 5-minute cron tick); use it for embed/rerank/LLM/
 * decision whenever an appropriate free model is available;
 * slightly prioritize more hours over higher quality when picking
 * the GPU model. Every on/off emits a Live-feed event.
 *
 * EMBEDDING SPACE RULE: query vectors only compare with stored
 * vectors from the SAME model/space. Atlas pinned
 * Snowflake/snowflake-arctic-embed-m-v2.0 (768d); /embed defaults
 * space "atlas"; alternates explicit shadow/migration opt-ins;
 * fallback NEVER crosses spaces.
 *
 * Auth: capability bearer tokens (AI_ROUTER_TOKENS JSON
 * {"<token>": ["ai:rerank"|"ai:embed"|"ai:decision"|"ai:batch"|
 * "ai:usage"|"ai:admin"|"ai:*"]}). No tokens configured = closed.
 * Provider keys arrive as Worker secrets by name; missing key =
 * leg absent, named in /providers, never a silent substitution.
 */

import {
  DEFAULT_GPU_TUNING,
  reviewCadence,
  reviewDue,
  tuneGpu,
  type GpuObservations,
  type GpuTuningConfig,
} from "./gpu-tuning";

export interface Env {
  AI: Ai;
  METER?: KVNamespace;
  AI_ROUTER_TOKENS?: string;
  /** Additive scoped-token table (same JSON shape), unioned with
   * AI_ROUTER_TOKENS at auth time. Lets a lane re-mint a
   * least-privilege bearer (e.g. enrichment: rerank/embed/decision/
   * batch/usage, no admin) by setting one new secret, without
   * replacing — and thereby revoking — the existing token table
   * whose values are not recoverable from the Worker. */
  AI_ROUTER_TOKENS_EXTRA?: string;
  VOYAGE_API_KEY?: string;
  COHERE_API_KEY?: string;
  OPENAI_API_KEY?: string;
  ANTHROPIC_API_KEY?: string;
  JEV_API_KEY?: string;
  /** OpenCode Zen keys, one per account: JSON array or single key. */
  OPENCODE_API_KEYS?: string;
  OPENCODE_API_KEY?: string;
  GROQ_API_KEY?: string;
  MISTRAL_API_KEY?: string;
  GEMINI_API_KEY?: string;
  /** Gemini routing stays OFF unless exactly "1" (Drew 2027-01-02). */
  GEMINI_ENABLED?: string;
  SERVICE_BASE?: string;
  SERVICE_TOKEN?: string;
  ACCESS_CLIENT_ID?: string;
  ACCESS_CLIENT_SECRET?: string;
  DAILY_CAP_USD?: string;
  VERSION?: string;
  /** PM Live feed ingestion (optional; events always queue in KV). */
  PM_LIVE?: { recordLiveEvents(entries: unknown): Promise<unknown> };
  PM_LIVE_URL?: string;
  PM_LIVE_TOKEN?: string;
  /** Cloudflare API checks (Workers AI usage / account health). */
  CF_API_TOKEN?: string;
  CF_ACCOUNT_ID?: string;
  /** Atlas (Turso shard) embed store; absent = KV queue for drain. */
  TURSO_ATLAS_TOKEN?: string;
  ATLAS_SHARD_HOST?: string;
  /** Atlas content shard (entities + chunk_entity_links graph);
   * falls back to TURSO_ATLAS_TOKEN. Secret by name:
   * turso.atlas-core-internal-content-token. */
  TURSO_CONTENT_TOKEN?: string;
  ATLAS_CONTENT_HOST?: string;
  /** GCP GPU leg (free-credit only; see gpuPolicy). Endpoint serves
   *  POST /rerank, /embed, /v1/chat/completions; control URL accepts
   *  POST {action:"start"|"stop", reason} to power the GPU. */
  GCP_GPU_ENDPOINT?: string;
  GCP_GPU_TOKEN?: string;
  GCP_GPU_CONTROL_URL?: string;
  GCP_GPU_HOURLY_USD?: string;
  /** Monthly free credit the GPU may burn (default 100, Ultra). */
  GCP_GPU_FREE_CREDITS_USD?: string;
  /** ISO time free credit ends; after it the GPU never runs. */
  GCP_GPU_FREE_UNTIL?: string;
  GCP_GPU_IDLE_OFF_MINUTES?: string;
  /** JSON [{id, hourly_usd, quality}] model ladder. */
  GCP_GPU_MODELS?: string;
  /** Optional, GET /api/doc only: raises the GitHub API rate limit.
   * Never required; public repos only either way (a token that can
   * see a private repo does not make it servable — see docRoute). */
  GITHUB_TOKEN?: string;
}

export const ATLAS_MODEL = "Snowflake/snowflake-arctic-embed-m-v2.0";
export const ATLAS_DIMS = 768;

type Cap = "ai:rerank" | "ai:embed" | "ai:decision" | "ai:batch" | "ai:usage" | "ai:admin";
export type Provider =
  | "workers-ai"
  | "voyage"
  | "cohere"
  | "openai"
  | "anthropic"
  | "jev"
  | "opencode"
  | "groq"
  | "mistral"
  | "gemini"
  | "atlas-service"
  | "gcp-gpu";
type Kind = "rerank" | "embed" | "decision";

/** USD per 1M input tokens (output where it differs), census 2027-01-02. */
export const PRICE: Record<string, { in: number; out?: number }> = {
  "workers-ai:rerank": { in: 0.003 },
  "voyage:rerank": { in: 0.02 },
  "cohere:rerank": { in: 0.02 },
  "workers-ai:embed": { in: 0.012 },
  "voyage:embed": { in: 0.02 },
  "cohere:embed": { in: 0.08 },
  "openai:embed": { in: 0.02 },
  "atlas-service:embed": { in: 0 },
  "workers-ai:decision": { in: 0.038 },
  "jev:decision": { in: 0.042 },
  "opencode:decision": { in: 0 },
  "groq:decision": { in: 0 },
  "mistral:decision": { in: 0.15, out: 0.6 },
  "openai:decision": { in: 0.1, out: 0.4 },
  "openai:rerank": { in: 0.1, out: 0.4 }, // Luna search rerank, decision-class price
  "anthropic:decision": { in: 1, out: 5 },
  "gemini:decision": { in: 0.1, out: 0.4 },
  // GPU cost is runtime hours against free credit, not tokens.
  "gcp-gpu:rerank": { in: 0 },
  "gcp-gpu:embed": { in: 0 },
  "gcp-gpu:decision": { in: 0 },
};

/** Free tiers wired into the pool, with rollover period. */
export const FREE_TIERS: Record<string, { period: "daily" | "weekly" | "monthly" | "pool"; allowance: string }> = {
  "workers-ai": { period: "daily", allowance: "10,000 Neurons/day, resets 00:00 UTC" },
  voyage: { period: "pool", allowance: "200M free tokens per model, one-time pool" },
  cohere: { period: "monthly", allowance: "trial key 1,000 calls/mo" },
  opencode: { period: "daily", allowance: "Zen free models $0 (big-pickle etc), account-gated" },
  groq: { period: "daily", allowance: "free plan 100 RPD / 200k TPD per model" },
  jev: { period: "pool", allowance: "no free tier; prepaid balance" },
  openai: { period: "pool", allowance: "no free API tier; PAYG balance" },
  anthropic: { period: "pool", allowance: "no free API tier; PAYG balance" },
  mistral: { period: "monthly", allowance: "free mode (trains on inputs unless opted out)" },
  gemini: { period: "daily", allowance: "free tier exists but DISABLED here (Drew)" },
  "gcp-gpu": {
    period: "monthly",
    allowance:
      "NO free GPU tier on GCP; Cloud Run L4 ~$1.05/hr against $100/mo Ultra credits, runs only while credit remains, off when other pools can handle or idle",
  },
};

const estTokens = (s: string) => Math.max(1, Math.ceil(s.length / 4));
const today = () => new Date().toISOString().slice(0, 10);
export function periodKey(period: string, d = new Date()): string {
  const iso = d.toISOString();
  if (period === "daily") return iso.slice(0, 10);
  if (period === "monthly") return iso.slice(0, 7);
  if (period === "weekly") {
    const t = Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate());
    const day = (d.getUTCDay() + 6) % 7;
    return new Date(t - day * 86400_000).toISOString().slice(0, 10);
  }
  return "pool";
}
const uid = () => `${Date.now().toString(36)}-${crypto.randomUUID().slice(0, 8)}`;

function json(data: unknown, status = 200): Response {
  const body = new TextEncoder().encode(JSON.stringify(data));
  return new Response(body, {
    status,
    headers: { "content-type": "application/json", "content-length": String(body.byteLength) },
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
export function tokenTable(env: Env): Record<string, string[]> {
  const table: Record<string, string[]> = {};
  for (const raw of [env.AI_ROUTER_TOKENS, env.AI_ROUTER_TOKENS_EXTRA]) {
    if (!raw) continue;
    try {
      for (const [token, caps] of Object.entries(JSON.parse(raw) as Record<string, string[]>)) {
        table[token] = [...new Set([...(table[token] ?? []), ...caps])];
      }
    } catch {
      /* a malformed table contributes nothing; fail closed per-table */
    }
  }
  return table;
}
/** Capability scopes held by the request's bearer token, or null. */
async function authCaps(env: Env, req: Request): Promise<string[] | null> {
  const given = req.headers
    .get("authorization")
    ?.replace(/^Bearer\s+/i, "")
    .trim();
  if (!given) return null;
  for (const [token, caps] of Object.entries(tokenTable(env))) {
    if (await tokenEq(given, token)) return [...caps];
  }
  return null;
}
const hasCap = (caps: string[] | null, cap: Cap): caps is string[] =>
  caps !== null && (caps.includes(cap) || caps.includes("ai:*"));
export async function authorized(env: Env, req: Request, cap: Cap): Promise<boolean> {
  return hasCap(await authCaps(env, req), cap);
}

// --- KV helpers, redaction, query log, events --------------------------------
async function kvGet(env: Env, key: string): Promise<string | null> {
  return env.METER ? env.METER.get(key) : null;
}
async function kvPut(env: Env, key: string, v: string, ttl?: number): Promise<void> {
  if (env.METER) await env.METER.put(key, v, ttl ? { expirationTtl: ttl } : undefined);
}
async function meterGet(env: Env, key: string): Promise<number> {
  const v = await kvGet(env, key);
  return v ? Number(v) || 0 : 0;
}
async function meterAdd(env: Env, key: string, delta: number): Promise<void> {
  await kvPut(env, key, String((await meterGet(env, key)) + delta), 60 * 60 * 48);
}

const SECRET_KEY = /(key|token|secret|password|authorization|credential)/i;
export function redact(v: unknown, depth = 0): unknown {
  if (depth > 6) return "[depth]";
  if (Array.isArray(v)) return v.slice(0, 50).map((x) => redact(x, depth + 1));
  if (v && typeof v === "object") {
    const out: Record<string, unknown> = {};
    for (const [k, val] of Object.entries(v as Record<string, unknown>)) {
      out[k] = SECRET_KEY.test(k) ? "[redacted]" : redact(val, depth + 1);
    }
    return out;
  }
  if (typeof v === "string" && v.length > 2000) return v.slice(0, 2000) + "…[truncated]";
  return v;
}

/**
 * One trimmed/redacted node in a redaction tree. `trimmed` holds the
 * removed [start, end) ranges in the node's natural unit (string
 * chars, array items, object keys), and `originalLength` is that
 * unit's length before trimming. A secret leaf carries neither: the
 * secret's length is not recorded.
 */
export interface RedactionLeaf {
  trimmed?: [number, number][];
  originalLength?: number;
  kind: "string" | "array" | "object" | "depth" | "secret";
  secret?: true;
}
/**
 * Redaction tree mirroring the trimmed value's structure: object keys
 * (array indices as string keys) nest child nodes, and a node that was
 * itself trimmed also carries the RedactionLeaf fields (leaf fields
 * win over a same-named child key). Only trimmed nodes appear.
 */
export interface RedactionNode extends Partial<RedactionLeaf> {
  [key: string]: unknown;
}

/**
 * Trim a value for the query log and describe what was removed:
 * strings keep 512 chars, arrays 50 items, objects 100 keys, an
 * array/object at depth >= 6 becomes "[deep]", and secret-named
 * object values become "[redacted]" (leaf flagged secret:true, no
 * length recorded). Returns the trimmed value plus the redaction
 * tree (undefined when nothing was trimmed).
 */
export function trimWithRedaction(v: unknown, depth = 0): { value: unknown; redaction: RedactionNode | undefined } {
  if (typeof v === "string") {
    if (v.length <= 512) return { value: v, redaction: undefined };
    return {
      value: v.slice(0, 512),
      redaction: { trimmed: [[512, v.length]], originalLength: v.length, kind: "string" },
    };
  }
  if (depth >= 6 && v && typeof v === "object") {
    const len = Array.isArray(v) ? v.length : Object.keys(v).length;
    return { value: "[deep]", redaction: { trimmed: [[0, len]], originalLength: len, kind: "depth" } };
  }
  if (Array.isArray(v)) {
    const node: RedactionNode = {};
    const value = v.slice(0, 50).map((x, i) => {
      const r = trimWithRedaction(x, depth + 1);
      if (r.redaction) node[String(i)] = r.redaction;
      return r.value;
    });
    if (v.length > 50) {
      Object.assign(node, { trimmed: [[50, v.length]], originalLength: v.length, kind: "array" });
    }
    return { value, redaction: Object.keys(node).length ? node : undefined };
  }
  if (v && typeof v === "object") {
    const entries = Object.entries(v as Record<string, unknown>);
    const node: RedactionNode = {};
    const value: Record<string, unknown> = {};
    for (const [k, val] of entries.slice(0, 100)) {
      if (SECRET_KEY.test(k)) {
        value[k] = "[redacted]";
        node[k] = { kind: "secret", secret: true };
      } else {
        const r = trimWithRedaction(val, depth + 1);
        value[k] = r.value;
        if (r.redaction) node[k] = r.redaction;
      }
    }
    if (entries.length > 100) {
      Object.assign(node, { trimmed: [[100, entries.length]], originalLength: entries.length, kind: "object" });
    }
    return { value, redaction: Object.keys(node).length ? node : undefined };
  }
  return { value: v, redaction: undefined };
}

export interface QueryMeta {
  requestId: string;
  client: { authMethod: "capability_bearer"; scopes: string[] };
  redaction: { params: RedactionNode };
}
export interface QueryRecord {
  id: string;
  ts: string;
  kind: string;
  provider: string;
  model: string;
  status: "ok" | "error";
  input_tokens: number;
  output_tokens: number;
  cost_usd: number;
  cost_basis: "provider-usage" | "estimated";
  latency_ms: number;
  routing: string[];
  params: unknown;
  error?: string;
  cache_hit?: boolean;
  cacheable?: boolean;
  meta: QueryMeta;
}
/** Record every query (trimmed/redacted params + meta, capped) + cost counters. */
async function recordQuery(env: Env, r: QueryRecord): Promise<void> {
  let capped = JSON.stringify(r);
  if (capped.length > 8192) {
    // Keep the stored entry valid JSON with meta intact: params (the
    // bulk) go first, then the redaction tree, before any hard slice.
    capped = JSON.stringify({ ...r, params: "[truncated]" });
    if (capped.length > 8192) {
      capped = JSON.stringify({ ...r, params: "[truncated]", meta: { ...r.meta, redaction: { params: {} } } });
    }
    if (capped.length > 8192)
      capped = JSON.stringify({
        ...r,
        params: "[truncated]",
        routing: [],
        meta: { ...r.meta, redaction: { params: {} } },
      });
  }
  await kvPut(env, `query:${r.ts}:${r.id}`, capped, 60 * 60 * 24 * 30);
  await meterAdd(env, `spend:${today()}:${r.provider}`, r.cost_usd);
  await meterAdd(env, `tokens:${today()}:${r.provider}:${r.kind}`, r.input_tokens + r.output_tokens);
  await meterAdd(env, `calls:${today()}:${r.provider}:${r.kind}`, 1);
}

export interface PoolEvent {
  id: string;
  ts: string;
  type: string;
  message: string;
  data?: unknown;
}
/** Pool/free-tier event: KV queue + PM Live feed push when configured. */
export async function emitEvent(env: Env, type: string, message: string, data?: unknown): Promise<PoolEvent> {
  const ev: PoolEvent = { id: uid(), ts: new Date().toISOString(), type, message, data: redact(data) };
  await kvPut(env, `event:${ev.ts}:${ev.id}`, JSON.stringify(ev), 60 * 60 * 24 * 30);
  if (env.PM_LIVE) {
    try {
      await env.PM_LIVE.recordLiveEvents([
        {
          at: Date.now(),
          who: "AI router",
          method: `notifications/${type}`,
          tool: message.slice(0, 160),
          status: 200,
          outcome: "done",
          latencyMs: 0,
          params: { type, message, data: ev.data },
        },
      ]);
    } catch {
      /* KV queue is the record */
    }
  }
  if (env.PM_LIVE_URL) {
    try {
      await fetch(env.PM_LIVE_URL, {
        method: "POST",
        headers: {
          "content-type": "application/json",
          ...(env.PM_LIVE_TOKEN ? { authorization: `Bearer ${env.PM_LIVE_TOKEN}` } : {}),
        },
        body: JSON.stringify({ source: "ai-router", ...ev }),
      });
    } catch {
      /* KV queue is the record; push is best-effort */
    }
  }
  return ev;
}

// --- pool configuration -------------------------------------------------------
export interface PoolEntry {
  enabled: boolean;
  favor: number;
  mode: "free-first" | "cheapest" | "precision" | "disabled";
}
export type PoolConfig = Record<string, PoolEntry>;
export const DEFAULT_POOL: PoolConfig = {
  "workers-ai": { enabled: true, favor: 100, mode: "free-first" },
  opencode: { enabled: true, favor: 90, mode: "free-first" },
  groq: { enabled: true, favor: 85, mode: "free-first" },
  jev: { enabled: true, favor: 70, mode: "cheapest" },
  voyage: { enabled: true, favor: 60, mode: "free-first" },
  cohere: { enabled: true, favor: 50, mode: "cheapest" },
  mistral: { enabled: true, favor: 40, mode: "cheapest" },
  openai: { enabled: true, favor: 30, mode: "cheapest" },
  anthropic: { enabled: true, favor: 20, mode: "precision" },
  "atlas-service": { enabled: true, favor: 100, mode: "free-first" },
  gemini: { enabled: false, favor: 0, mode: "disabled" },
  // Overflow only: pool() always tries gcp-gpu last and gpuPolicy
  // gates it, whatever the favor says.
  "gcp-gpu": { enabled: true, favor: 65, mode: "free-first" },
};
export async function poolConfig(env: Env): Promise<PoolConfig> {
  const raw = await kvGet(env, "pool:config");
  const cfg: PoolConfig = JSON.parse(JSON.stringify(DEFAULT_POOL));
  if (raw) {
    try {
      const saved = JSON.parse(raw) as PoolConfig;
      for (const [k, v] of Object.entries(saved)) if (cfg[k]) cfg[k] = { ...cfg[k], ...v };
    } catch {
      /* defaults stand */
    }
  }
  // Gemini hard gate: disabled unless Drew flips the env switch.
  if (env.GEMINI_ENABLED !== "1") cfg.gemini = { enabled: false, favor: 0, mode: "disabled" };
  return cfg;
}
export function keyed(env: Env, p: Provider): boolean {
  switch (p) {
    case "workers-ai":
      return Boolean(env.AI);
    case "voyage":
      return Boolean(env.VOYAGE_API_KEY);
    case "cohere":
      return Boolean(env.COHERE_API_KEY);
    case "openai":
      return Boolean(env.OPENAI_API_KEY);
    case "anthropic":
      return Boolean(env.ANTHROPIC_API_KEY);
    case "jev":
      return Boolean(env.JEV_API_KEY);
    case "opencode":
      return opencodeKeys(env).length > 0;
    case "groq":
      return Boolean(env.GROQ_API_KEY);
    case "mistral":
      return Boolean(env.MISTRAL_API_KEY);
    case "gemini":
      return Boolean(env.GEMINI_API_KEY);
    case "atlas-service":
      return Boolean(env.SERVICE_TOKEN && env.ACCESS_CLIENT_ID && env.ACCESS_CLIENT_SECRET);
    case "gcp-gpu":
      return Boolean(env.GCP_GPU_ENDPOINT && env.GCP_GPU_TOKEN);
  }
}
export function opencodeKeys(env: Env): string[] {
  if (env.OPENCODE_API_KEYS) {
    try {
      const v = JSON.parse(env.OPENCODE_API_KEYS) as unknown;
      if (Array.isArray(v)) return v.map(String).filter(Boolean);
    } catch {
      /* fall through */
    }
    return env.OPENCODE_API_KEYS.split(",")
      .map((s) => s.trim())
      .filter(Boolean);
  }
  return env.OPENCODE_API_KEY ? [env.OPENCODE_API_KEY] : [];
}
export function capUsd(env: Env): number {
  const n = Number(env.DAILY_CAP_USD ?? "1");
  return Number.isFinite(n) && n >= 0 ? n : 1;
}
export function costUsd(provider: string, kind: string, inTok: number, outTok = 0): number {
  const p = PRICE[`${provider}:${kind}`] ?? { in: 0 };
  return (inTok / 1e6) * p.in + (outTok / 1e6) * (p.out ?? 0);
}

// --- response cache + Atlas embed store (Drew 2027-01-02 04:22) --------------
// Cacheable responses are marked internally and reused. Security still
// executes on every hit: route capability auth runs before lookup,
// sensitivity is re-checked, and a hit from a now-disabled provider is
// treated as a miss. Secret/local-only tiers and secret-named params
// are never cached. Clear = generation bump (POST /cache/clear);
// auto-invalidate when the Atlas service version changes (cron check)
// or the pinned embed model changes (model is in the embed cache key).
const BLOCKED_TIERS = new Set(["secret-bearing", "secret", "local-only", "sensitive"]);
export function sensitivityOf(body: Record<string, unknown>): string {
  return String(body.sensitivity ?? "").toLowerCase();
}
export function containsSecretKey(v: unknown, depth = 0): boolean {
  if (depth > 6 || !v || typeof v !== "object") return false;
  if (Array.isArray(v)) return v.some((x) => containsSecretKey(x, depth + 1));
  return Object.entries(v as Record<string, unknown>).some(
    ([k, val]) => SECRET_KEY.test(k) || containsSecretKey(val, depth + 1),
  );
}
export function isCacheable(body: Record<string, unknown>): boolean {
  return body.cache !== false && !BLOCKED_TIERS.has(sensitivityOf(body)) && !containsSecretKey(body);
}
function canonical(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(canonical).join(",")}]`;
  if (v && typeof v === "object") {
    return `{${Object.keys(v as object)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${canonical((v as Record<string, unknown>)[k])}`)
      .join(",")}}`;
  }
  return JSON.stringify(v) ?? "null";
}
async function sha256hex(s: string): Promise<string> {
  const d = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(s));
  return [...new Uint8Array(d)].map((b) => b.toString(16).padStart(2, "0")).join("");
}
async function cacheGen(env: Env, kind: Kind): Promise<string> {
  return `${(await kvGet(env, "cache:gen:all")) ?? "1"}.${(await kvGet(env, `cache:gen:${kind}`)) ?? "1"}`;
}
export async function clearCache(env: Env, kind?: Kind, why = "manual clear"): Promise<Record<string, string>> {
  const kinds: (Kind | "all")[] = kind ? [kind] : ["all"];
  const gens: Record<string, string> = {};
  for (const k of kinds) {
    const next = String((Number(await kvGet(env, `cache:gen:${k}`)) || 1) + 1);
    await kvPut(env, `cache:gen:${k}`, next);
    gens[k] = next;
  }
  await emitEvent(env, "cache.clear", `AI router cache cleared (${kind ?? "all"}): ${why}`, { gens });
  return gens;
}
interface CacheEntry<T> {
  value: T;
  provider: Provider;
  model: string;
  ts: string;
  cacheable: true;
}

const TOPIC_WORDS: Record<string, string[]> = {
  "fleet-repos": ["repo", "github", "pull request", "commit", "issue"],
  "work-engineering": ["code", "bug", "test", "build", "deploy", "api"],
  "agent-tooling": ["agent", "mcp", "prompt", "model", "llm", "tool"],
  finances: ["money", "bank", "tax", "invoice", "budget", "price"],
  "infra-nix": ["nix", "nixos", "flake", "systemd", "server"],
  "models-and-plans": ["quota", "subscription", "plan", "tokens", "pool"],
  content: ["write", "blog", "video", "post", "draft"],
  security: ["secret", "token", "auth", "password", "security"],
  cloudflare: ["cloudflare", "worker", "dns", "r2", "kv", "d1"],
  health: ["health", "doctor", "sleep", "pain"],
  "personal-admin": ["calendar", "email", "appointment", "reminder"],
  "home-lab": ["home", "router", "network", "cluster", "lab"],
  "people-pets": ["dog", "cat", "joyce", "family"],
  media: ["music", "movie", "game", "photo"],
};
/** Deterministic local auto-categorize (no model call, never blocks). */
export function categorize(text: string): { topic: string; kind: string; confidence: number } {
  const t = text.toLowerCase();
  let best = "misc",
    score = 0,
    total = 0;
  for (const [topic, words] of Object.entries(TOPIC_WORDS)) {
    const n = words.reduce((a, w) => a + (t.includes(w) ? 1 : 0), 0);
    total += n;
    if (n > score) {
      score = n;
      best = topic;
    }
  }
  const kind = /```|function |const |import |=>|def |class /.test(text)
    ? "code"
    : /^\s*[{[]/.test(text)
      ? "data"
      : "prose";
  return { topic: best, kind, confidence: total ? Math.round((score / total) * 100) / 100 : 0 };
}

export interface EmbedStoreRecord {
  content_hash: string;
  space: string;
  model: string;
  dims: number;
  vector: number[];
  category: string;
  kind: string;
  confidence: number;
  sensitivity: string;
  text: string | null;
  created_at: string;
}
async function tursoExecute(env: Env, sql: string, args: unknown[]): Promise<void> {
  const host = env.ATLAS_SHARD_HOST ?? "atlas-core-internal-fleet-repos-01-dezren39.aws-us-east-1.turso.io";
  const arg = (v: unknown) =>
    v === null
      ? { type: "null" }
      : typeof v === "number" && Number.isInteger(v)
        ? { type: "integer", value: String(v) }
        : typeof v === "number"
          ? { type: "float", value: v }
          : { type: "text", value: String(v) };
  const r = await fetch(`https://${host}/v2/pipeline`, {
    method: "POST",
    headers: { authorization: `Bearer ${env.TURSO_ATLAS_TOKEN}`, "content-type": "application/json" },
    body: JSON.stringify({ requests: [{ type: "execute", stmt: { sql, args: args.map(arg) } }, { type: "close" }] }),
  });
  const body: any = await r.json().catch(() => ({}));
  if (!r.ok || body.results?.[0]?.type === "error") {
    throw new Error(`atlas embed store HTTP ${r.status}: ${JSON.stringify(body).slice(0, 200)}`);
  }
}
/**
 * Store every embed in Atlas + auto-categorize. Runs via waitUntil;
 * never blocks the response. Text is stored only for shareable /
 * personal / unspecified tiers; blocked tiers store hash+vector only.
 * Without a Turso token, records queue in KV for the drain lane.
 */
export async function storeEmbeds(
  env: Env,
  texts: string[],
  vectors: number[][],
  space: string,
  model: string,
  sensitivity: string,
): Promise<{ stored: number; queued: number }> {
  const records: EmbedStoreRecord[] = [];
  for (let i = 0; i < texts.length; i++) {
    const cat = categorize(texts[i]);
    records.push({
      content_hash: await sha256hex(texts[i]),
      space,
      model,
      dims: vectors[i]?.length ?? 0,
      vector: vectors[i] ?? [],
      category: cat.topic,
      kind: cat.kind,
      confidence: cat.confidence,
      sensitivity: sensitivity || "unspecified",
      text: BLOCKED_TIERS.has(sensitivity) ? null : texts[i].slice(0, 8000),
      created_at: new Date().toISOString(),
    });
  }
  if (env.TURSO_ATLAS_TOKEN) {
    try {
      await tursoExecute(
        env,
        `CREATE TABLE IF NOT EXISTS router_embeds (
      content_hash TEXT NOT NULL, space TEXT NOT NULL, model TEXT NOT NULL,
      dims INTEGER NOT NULL, vector_json TEXT NOT NULL, category TEXT NOT NULL,
      kind TEXT NOT NULL, confidence REAL, sensitivity TEXT NOT NULL,
      text TEXT, created_at TEXT NOT NULL,
      PRIMARY KEY (content_hash, space, model))`,
        [],
      );
      for (const r of records) {
        await tursoExecute(env, `INSERT OR REPLACE INTO router_embeds VALUES (?,?,?,?,?,?,?,?,?,?,?)`, [
          r.content_hash,
          r.space,
          r.model,
          r.dims,
          JSON.stringify(r.vector),
          r.category,
          r.kind,
          r.confidence,
          r.sensitivity,
          r.text,
          r.created_at,
        ]);
      }
      await meterAdd(env, `embeds:stored:${today()}`, records.length);
      return { stored: records.length, queued: 0 };
    } catch (e) {
      // Never lose an embed: fall through to the KV queue + event.
      await emitEvent(env, "embed.store_failed", `Atlas Turso store failed, queued in KV: ${(e as Error).message}`, {
        space,
      });
    }
  }
  for (const r of records) {
    await kvPut(env, `embed-store:${r.space}:${r.content_hash}`, JSON.stringify(r), 60 * 60 * 24 * 90);
  }
  await meterAdd(env, `embeds:queued:${today()}`, records.length);
  return { stored: 0, queued: records.length };
}

export interface NodeSummaryRecord {
  node_id: string;
  node_kind: string;
  path: string;
  sensitivity: string;
  summary: string;
  classifications: unknown[];
  content_hash: string;
  source: string;
  created_at: string;
}
const NODE_KINDS = new Set(["repo", "dir", "file", "part"]);
const SENSITIVITIES = new Set(["public", "internal", "private", "sensitive"]);
/** Atlas node-summary ingest (Colab repo notebooks, Drew 2027-01-02):
 * summaries/classifications keyed by node_id land in the Atlas Turso
 * shard (KV queue fallback), same store as router_embeds. Sensitivity
 * rides every record so query pre-filtering never surfaces more-private
 * nodes. Embeddings, when supplied, must be Atlas-space 768d and are
 * stored via storeEmbeds. */
export async function storeNodeSummaries(
  env: Env,
  nodes: Record<string, unknown>[],
): Promise<{ stored: number; queued: number; embeds_stored: number }> {
  const records: NodeSummaryRecord[] = [];
  const embedTexts: string[] = [];
  const embedVecs: number[][] = [];
  for (const n of nodes) {
    const node_id = String(n.node_id ?? n.id ?? "");
    const node_kind = String(n.node_kind ?? n.kind ?? "");
    const sensitivity = String(n.sensitivity ?? "");
    if (!node_id || !NODE_KINDS.has(node_kind) || !SENSITIVITIES.has(sensitivity))
      throw new ProviderError(
        400,
        `node needs node_id, node_kind repo|dir|file|part, sensitivity public|internal|private|sensitive (got ${node_id}/${node_kind}/${sensitivity})`,
      );
    const summary = String(n.summary ?? "").slice(0, 16000);
    const classifications = Array.isArray(n.classifications) ? n.classifications : [];
    records.push({
      node_id,
      node_kind,
      path: String(n.path ?? "").slice(0, 1024),
      sensitivity,
      summary,
      classifications,
      content_hash: String(n.content_hash ?? n.hash ?? "") || (await sha256hex(summary)),
      source: String(n.source ?? "colab-notebooks").slice(0, 128),
      created_at: new Date().toISOString(),
    });
    const vec = n.embedding;
    if (Array.isArray(vec)) {
      if (vec.length !== ATLAS_DIMS)
        throw new ProviderError(400, `node ${node_id} embedding must be ${ATLAS_DIMS}d Atlas space, got ${vec.length}`);
      if (summary) {
        embedTexts.push(summary);
        embedVecs.push(vec as number[]);
      }
    }
  }
  let stored = 0,
    queued = 0;
  if (env.TURSO_ATLAS_TOKEN) {
    try {
      await tursoExecute(
        env,
        `CREATE TABLE IF NOT EXISTS atlas_node_summaries (
        node_id TEXT NOT NULL, node_kind TEXT NOT NULL, path TEXT NOT NULL,
        sensitivity TEXT NOT NULL, summary TEXT NOT NULL,
        classifications_json TEXT NOT NULL, content_hash TEXT NOT NULL,
        source TEXT NOT NULL, created_at TEXT NOT NULL,
        PRIMARY KEY (node_id, content_hash))`,
        [],
      );
      for (const r of records) {
        await tursoExecute(env, `INSERT OR REPLACE INTO atlas_node_summaries VALUES (?,?,?,?,?,?,?,?,?)`, [
          r.node_id,
          r.node_kind,
          r.path,
          r.sensitivity,
          r.summary,
          JSON.stringify(r.classifications),
          r.content_hash,
          r.source,
          r.created_at,
        ]);
        stored++;
      }
    } catch (e) {
      await emitEvent(
        env,
        "atlas.node_summary_store_failed",
        `Atlas node-summary Turso store failed, queued in KV: ${(e as Error).message}`,
        {},
      );
      stored = 0;
    }
  }
  if (!stored) {
    for (const r of records) {
      await kvPut(
        env,
        `node-summary:${await sha256hex(r.node_id)}:${r.content_hash}`,
        JSON.stringify(r),
        60 * 60 * 24 * 90,
      );
      queued++;
    }
  }
  let embeds_stored = 0;
  if (embedTexts.length) {
    const sensitivity = records[0]?.sensitivity ?? "internal";
    const res = await storeEmbeds(env, embedTexts, embedVecs, "atlas", ATLAS_MODEL, sensitivity);
    embeds_stored = res.stored + res.queued;
  }
  await meterAdd(env, `node_summaries:${today()}`, records.length);
  return { stored, queued, embeds_stored };
}

// --- search traces (Drew 2027-01-02 11:57) -----------------------------------
// Every deterministic/Luna preprocess+rerank I/O is stored with its
// sensitivity. Normal tiers land in the Atlas `search_traces` table (KV
// queue fallback `search-trace:<id>`). Secret tiers (secret, local-only,
// secret-bearing) never carry plaintext into the normal table or normal
// queue: Atlas keeps metadata + payload hash + embedding in
// `search_traces_secret`, and the full payload queues for the Drive drain
// under `trace-secret-drive:<id>` (bucket marked secret). The Worker holds
// no Drive credentials; the drain lane pushes to the secret Drive folder.
// Fail closed: with neither Atlas nor KV for a secret trace, the trace
// is refused (event only), never written to a normal key. Traces are
// uncacheable for secret tiers via BLOCKED_TIERS; embedding uses the
// in-account Workers AI leg only (`@cf/baai/bge-m3`, the same leg the
// embed pool already lists), null if that is unavailable — secret trace
// text never reaches an external embed provider. NOTE: that leg is a
// separate vector space from the Atlas Snowflake 768d space, so trace
// similarity search must embed queries with bge-m3 too, never Atlas.
export const SECRET_TRACE_TIERS = new Set(["secret", "local-only", "secret-bearing"]);

export interface SearchTraceInput {
  id?: string;
  kind: string;
  sensitivity?: string;
  model?: string | null;
  effort?: string | null;
  cache?: string | null;
  input: unknown;
  output: unknown;
  embedding?: number[] | null;
}
export interface SearchTraceStored {
  id: string;
  kind: string;
  sensitivity: string;
  bucket: "normal" | "secret";
  model: string | null;
  effort: string | null;
  cache: string | null;
  payload_hash: string;
  input: unknown;
  output: unknown;
  embedding: number[] | null;
  created_at: string;
}
async function traceEmbedding(env: Env, text: string): Promise<number[] | null> {
  try {
    const r = await embedWorkersAi(env, [text.slice(0, 8000)]);
    return r.value[0] ?? null;
  } catch {
    return null;
  }
}
export async function storeSearchTrace(
  env: Env,
  rec: SearchTraceInput,
): Promise<{ bucket: "normal" | "secret"; stored: number; queued: number; embedded: boolean }> {
  const kind = String(rec.kind);
  const sensitivity = String(rec.sensitivity ?? "internal") || "internal";
  const secret = SECRET_TRACE_TIERS.has(sensitivity);
  const bucket = secret ? "secret" : "normal";
  const payload_hash = await sha256hex(canonical([rec.input, rec.output]));
  const id = rec.id || (await sha256hex(canonical([kind, rec.input, rec.output]))).slice(0, 32);
  const embedding = rec.embedding ?? (await traceEmbedding(env, canonical([rec.input, rec.output])));
  const stored: SearchTraceStored = {
    id,
    kind,
    sensitivity,
    bucket,
    model: rec.model ?? null,
    effort: rec.effort ?? null,
    cache: rec.cache ?? null,
    payload_hash,
    input: rec.input,
    output: rec.output,
    embedding,
    created_at: new Date().toISOString(),
  };

  if (secret) {
    if (!env.TURSO_ATLAS_TOKEN && !env.METER) {
      await emitEvent(
        env,
        "search_trace.refused",
        "secret search trace refused: no secret sink (Atlas shard and KV both absent)",
        { kind, sensitivity },
      );
      return { bucket, stored: 0, queued: 0, embedded: Boolean(embedding) };
    }
    let secretStored = false;
    if (env.TURSO_ATLAS_TOKEN) {
      try {
        await tursoExecute(
          env,
          `CREATE TABLE IF NOT EXISTS search_traces_secret (
          id TEXT NOT NULL, kind TEXT NOT NULL, sensitivity TEXT NOT NULL,
          bucket TEXT NOT NULL, model TEXT, effort TEXT, cache TEXT,
          payload_hash TEXT NOT NULL, embedding_json TEXT,
          drive_pointer TEXT NOT NULL, created_at TEXT NOT NULL,
          PRIMARY KEY (id))`,
          [],
        );
        await tursoExecute(env, `INSERT OR REPLACE INTO search_traces_secret VALUES (?,?,?,?,?,?,?,?,?,?,?)`, [
          stored.id,
          stored.kind,
          stored.sensitivity,
          stored.bucket,
          stored.model,
          stored.effort,
          stored.cache,
          stored.payload_hash,
          stored.embedding === null ? null : JSON.stringify(stored.embedding),
          stored.id,
          stored.created_at,
        ]);
        secretStored = true;
      } catch (e) {
        await emitEvent(
          env,
          "search_trace.store_failed",
          `Atlas secret search-trace store failed: ${(e as Error).message}`,
          { kind, sensitivity },
        );
      }
    }
    // Full payload, only here: the Drive drain owns the plaintext archive.
    // Metadata (search_traces_secret) never carries input/output.
    await kvPut(env, `trace-secret-drive:${stored.id}`, JSON.stringify({ ...stored, drive: true }), 60 * 60 * 24 * 90);
    if (!env.METER) {
      // Atlas-only: the archive has no queue to ride; say so, never reroute.
      await emitEvent(
        env,
        "search_trace.drive_queue_unavailable",
        "secret search trace stored in Atlas only: KV absent, Drive drain cannot take the payload",
        { kind, sensitivity },
      );
    }
    await meterAdd(env, `search_traces:secret:${today()}`, 1);
    return { bucket, stored: secretStored ? 1 : 0, queued: env.METER ? 1 : 0, embedded: Boolean(embedding) };
  }

  if (env.TURSO_ATLAS_TOKEN) {
    try {
      await tursoExecute(
        env,
        `CREATE TABLE IF NOT EXISTS search_traces (
        id TEXT NOT NULL, kind TEXT NOT NULL, sensitivity TEXT NOT NULL,
        bucket TEXT NOT NULL, model TEXT, effort TEXT, cache TEXT,
        payload_hash TEXT NOT NULL, input_json TEXT NOT NULL,
        output_json TEXT NOT NULL, embedding_json TEXT, created_at TEXT NOT NULL,
        PRIMARY KEY (id))`,
        [],
      );
      await tursoExecute(env, `INSERT OR REPLACE INTO search_traces VALUES (?,?,?,?,?,?,?,?,?,?,?,?)`, [
        stored.id,
        stored.kind,
        stored.sensitivity,
        stored.bucket,
        stored.model,
        stored.effort,
        stored.cache,
        stored.payload_hash,
        JSON.stringify(stored.input),
        JSON.stringify(stored.output),
        stored.embedding === null ? null : JSON.stringify(stored.embedding),
        stored.created_at,
      ]);
      await meterAdd(env, `search_traces:stored:${today()}`, 1);
      return { bucket, stored: 1, queued: 0, embedded: Boolean(embedding) };
    } catch (e) {
      // Never lose a normal trace: fall through to the KV queue + event.
      await emitEvent(
        env,
        "search_trace.store_failed",
        `Atlas Turso search-trace store failed, queued in KV: ${(e as Error).message}`,
        {
          kind,
          sensitivity,
        },
      );
    }
  }
  await kvPut(env, `search-trace:${stored.id}`, JSON.stringify(stored), 60 * 60 * 24 * 90);
  await meterAdd(env, `search_traces:queued:${today()}`, 1);
  return { bucket, stored: 0, queued: env.METER ? 1 : 0, embedded: Boolean(embedding) };
}
/** Never block or fail a response on trace storage. */
function queueSearchTrace(env: Env, ctx: ExecutionContext | undefined, rec: SearchTraceInput): void {
  const p = storeSearchTrace(env, rec).catch(async (e) => {
    await emitEvent(env, "search_trace.store_failed", `search trace store failed: ${(e as Error).message}`, {
      kind: rec.kind,
    });
  });
  if (ctx) ctx.waitUntil(p);
  else void p;
}

class ProviderError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}
interface Attempt<T> {
  provider: Provider;
  model: string;
  run: () => Promise<{ value: T; inTok?: number; outTok?: number }>;
}

// --- GCP GPU spend/pool policy (Drew 2027-01-02 04:24) -----------------------
export interface GpuModel {
  id: string;
  hourly_usd: number;
  quality: number;
}
export function gpuModels(env: Env): GpuModel[] {
  if (env.GCP_GPU_MODELS) {
    try {
      const v = JSON.parse(env.GCP_GPU_MODELS) as GpuModel[];
      const ok = v.filter((m) => m.id && m.hourly_usd > 0);
      if (ok.length) return ok.map((m) => ({ ...m, quality: m.quality ?? 1 }));
    } catch {
      /* defaults below */
    }
  }
  // Real smallest Cloud Run L4 instance (4 vCPU/16 GiB, us-central1
  // list 2027-01-02): GPU $0.0001867/s + CPU/mem = ~$1.05/hr.
  // There is NO free GPU tier; this burns the $100/mo credits.
  const hourly = Number(env.GCP_GPU_HOURLY_USD ?? "1.05");
  return [{ id: "default", hourly_usd: Number.isFinite(hourly) && hourly > 0 ? hourly : 1.05, quality: 1 }];
}
/** Slightly prioritize more hours over higher quality: score grows
 *  linearly with free hours left, only as quality^0.1 with quality. */
export function pickGpuModel(models: GpuModel[], freeUsd: number, qualityFloor = 0): GpuModel {
  const eligible = models.filter((m) => m.quality >= qualityFloor);
  const poolModels = eligible.length ? eligible : models;
  return [...poolModels].sort(
    (a, b) =>
      (freeUsd / b.hourly_usd) * Math.pow(Math.max(b.quality, 0.01), 0.1) -
      (freeUsd / a.hourly_usd) * Math.pow(Math.max(a.quality, 0.01), 0.1),
  )[0];
}
export interface GpuPolicyInput {
  freeRemainingUsd: number;
  hourlyUsd: number;
  nowMs: number;
  freeUntilMs?: number;
  otherPoolCanHandle: boolean;
  idleMinutes: number;
  idleOffMinutes: number;
  queued: number;
}
export function gpuPolicy(i: GpuPolicyInput): { action: "on" | "off"; reason: string; hoursRemaining: number } {
  const hoursRemaining = i.hourlyUsd > 0 ? Math.max(0, i.freeRemainingUsd / i.hourlyUsd) : 0;
  if (i.freeUntilMs !== undefined && i.nowMs >= i.freeUntilMs)
    return { action: "off", reason: "no-longer-free (free credit period ended)", hoursRemaining: 0 };
  if (i.freeRemainingUsd <= 0)
    return { action: "off", reason: "no-longer-free (free credit exhausted)", hoursRemaining: 0 };
  if (i.hourlyUsd > i.freeRemainingUsd)
    return {
      action: "off",
      reason: "no-longer-free (next GPU hour would exceed remaining free credit)",
      hoursRemaining,
    };
  if (i.queued <= 0 && i.otherPoolCanHandle)
    return { action: "off", reason: "other pool can handle it", hoursRemaining };
  if (i.queued <= 0 && i.idleMinutes >= i.idleOffMinutes)
    return { action: "off", reason: `low activity (idle ${Math.floor(i.idleMinutes)}m)`, hoursRemaining };
  return { action: "on", reason: "free model appropriate and other pools cannot handle it", hoursRemaining };
}
interface GpuState {
  on: boolean;
  since?: string;
  last_used?: string;
  last_tick?: string;
  month: string;
  spend_month_usd: number;
  model?: string;
  warned_month?: string;
}
async function gpuState(env: Env): Promise<GpuState> {
  const month = today().slice(0, 7);
  const raw = await kvGet(env, "gpu:state");
  let st: GpuState = { on: false, month, spend_month_usd: 0 };
  if (raw) {
    try {
      st = { ...st, ...(JSON.parse(raw) as GpuState) };
    } catch {
      /* fresh */
    }
  }
  if (st.month !== month) st = { ...st, month, spend_month_usd: 0, warned_month: undefined };
  return st;
}
export function gpuFreeCreditsUsd(env: Env): number {
  const n = Number(env.GCP_GPU_FREE_CREDITS_USD ?? "100");
  return Number.isFinite(n) && n >= 0 ? n : 100;
}
async function gpuSave(env: Env, st: GpuState): Promise<void> {
  await kvPut(env, "gpu:state", JSON.stringify(st), 60 * 60 * 24 * 62);
}
/** Accrue runtime spend, evaluate policy, power on/off, Live event
 *  on every transition and at 80% of free credit. */
export async function gpuTick(
  env: Env,
  opts: { otherPoolCanHandle: boolean; queued: number },
): Promise<Record<string, unknown>> {
  const st = await gpuState(env);
  const now = Date.now();
  const model = pickGpuModel(gpuModels(env), Math.max(0, gpuFreeCreditsUsd(env) - st.spend_month_usd));
  if (st.on && st.last_tick) {
    st.spend_month_usd += (model.hourly_usd * Math.max(0, now - Date.parse(st.last_tick))) / 3_600_000;
  }
  st.last_tick = new Date(now).toISOString();
  const freeRemaining = gpuFreeCreditsUsd(env) - st.spend_month_usd;
  const idleMinutes = st.last_used ? (now - Date.parse(st.last_used)) / 60_000 : Number.POSITIVE_INFINITY;
  const idleOff = Number(env.GCP_GPU_IDLE_OFF_MINUTES ?? "10");
  const decision = gpuPolicy({
    freeRemainingUsd: freeRemaining,
    hourlyUsd: model.hourly_usd,
    nowMs: now,
    freeUntilMs: env.GCP_GPU_FREE_UNTIL ? Date.parse(env.GCP_GPU_FREE_UNTIL) : undefined,
    otherPoolCanHandle: opts.otherPoolCanHandle && idleMinutes >= 2,
    idleMinutes,
    idleOffMinutes: Number.isFinite(idleOff) && idleOff > 0 ? idleOff : 10,
    queued: opts.queued,
  });
  if (freeRemaining <= gpuFreeCreditsUsd(env) * 0.2 && freeRemaining > 0 && st.warned_month !== st.month) {
    st.warned_month = st.month;
    await emitEvent(
      env,
      "gpu.spend-warning",
      `GCP GPU free credit 80% used: $${st.spend_month_usd.toFixed(2)} of $${gpuFreeCreditsUsd(env)} this month; it turns off when the credit runs out`,
      { spend_month_usd: st.spend_month_usd, free_remaining_usd: freeRemaining },
    );
  }
  const wantOn = decision.action === "on" && keyed(env, "gcp-gpu");
  if (wantOn !== st.on) {
    if (env.GCP_GPU_CONTROL_URL) {
      try {
        await httpJson(
          env.GCP_GPU_CONTROL_URL,
          {
            method: "POST",
            headers: bearer(env.GCP_GPU_TOKEN),
            body: JSON.stringify({ action: wantOn ? "start" : "stop", reason: decision.reason, model: model.id }),
          },
          "gcp gpu control",
        );
      } catch (e) {
        if (wantOn) {
          await gpuSave(env, st);
          throw e;
        }
        // Stop failed: keep state on so the next tick retries; event below says so.
        await emitEvent(
          env,
          "gpu.off-failed",
          `GCP GPU stop failed (${decision.reason}); will retry on next tick: ${(e as Error).message}`,
          { reason: decision.reason },
        );
        await gpuSave(env, st);
        return { on: st.on, reason: decision.reason, stop_failed: true };
      }
    }
    st.on = wantOn;
    st.since = wantOn ? new Date(now).toISOString() : undefined;
    st.model = model.id;
    await emitEvent(
      env,
      wantOn ? "gpu.on" : "gpu.off",
      wantOn
        ? `GCP GPU on (${model.id}, $${model.hourly_usd}/h against free credit, ~${decision.hoursRemaining.toFixed(1)} free hours left)`
        : `GCP GPU off — ${decision.reason}. Spent $${st.spend_month_usd.toFixed(2)} of $${gpuFreeCreditsUsd(env)} free credit this month`,
      {
        reason: decision.reason,
        model: model.id,
        spend_month_usd: st.spend_month_usd,
        free_remaining_usd: freeRemaining,
      },
    );
  }
  await gpuSave(env, st);
  return {
    on: st.on,
    reason: decision.reason,
    model: model.id,
    spend_month_usd: st.spend_month_usd,
    free_remaining_usd: freeRemaining,
    hours_remaining: decision.hoursRemaining,
    keyed: keyed(env, "gcp-gpu"),
  };
}
async function gpuUsed(env: Env): Promise<void> {
  const st = await gpuState(env);
  st.last_used = new Date().toISOString();
  await gpuSave(env, st);
}

/**
 * Run a pool: order by favor ratio (then price), skip disabled /
 * unkeyed / cooling / capped, fall through on error. Records the
 * query with automatic cost calculation either way.
 */
async function pool<T>(
  env: Env,
  kind: Kind,
  estIn: number,
  params: unknown,
  attempts: Attempt<T>[],
  cache?: { keyParams: unknown; cacheable: boolean },
  scopes: string[] = [],
): Promise<{
  value: T;
  provider: Provider;
  model: string;
  tried: string[];
  cost: number;
  query_id: string;
  cache_hit: boolean;
  cacheable: boolean;
}> {
  const trimmed = trimWithRedaction(params);
  const metaFor = (id: string): QueryMeta => ({
    requestId: id,
    client: { authMethod: "capability_bearer", scopes: [...scopes] },
    redaction: { params: trimmed.redaction ?? {} },
  });
  const cfg = await poolConfig(env);
  const t0cache = Date.now();
  let cacheKey: string | null = null;
  if (cache?.cacheable && env.METER) {
    cacheKey = `cache:${await cacheGen(env, kind)}:${kind}:${await sha256hex(canonical(cache.keyParams))}`;
    const raw = await kvGet(env, cacheKey);
    if (raw) {
      try {
        const hit = JSON.parse(raw) as CacheEntry<T>;
        const entry = cfg[hit.provider];
        // Security re-executed: disabled provider = miss, never serve.
        if (entry?.enabled && entry.mode !== "disabled") {
          await meterAdd(env, `cache:hits:${today()}`, 1);
          const rec: QueryRecord = {
            id: uid(),
            ts: new Date().toISOString(),
            kind,
            provider: hit.provider,
            model: hit.model,
            status: "ok",
            input_tokens: 0,
            output_tokens: 0,
            cost_usd: 0,
            cost_basis: "estimated",
            latency_ms: Date.now() - t0cache,
            routing: ["cache:hit", `${hit.provider}:cached`],
            params: trimmed.value,
            cache_hit: true,
            cacheable: true,
            meta: metaFor(""),
          };
          rec.meta = metaFor(rec.id);
          await recordQuery(env, rec);
          return {
            value: hit.value,
            provider: hit.provider,
            model: hit.model,
            tried: rec.routing,
            cost: 0,
            query_id: rec.id,
            cache_hit: true,
            cacheable: true,
          };
        }
      } catch {
        /* corrupt entry = miss */
      }
    }
    await meterAdd(env, `cache:misses:${today()}`, 1);
  }
  // GCP GPU is overflow only: always last, whatever its favor.
  const ordered = [...attempts].sort(
    (a, b) =>
      Number(a.provider === "gcp-gpu") - Number(b.provider === "gcp-gpu") ||
      (cfg[b.provider]?.favor ?? 0) - (cfg[a.provider]?.favor ?? 0) ||
      (PRICE[`${a.provider}:${kind}`]?.in ?? 0) - (PRICE[`${b.provider}:${kind}`]?.in ?? 0),
  );
  const tried: string[] = [];
  let last: Error | null = null;
  const t0 = Date.now();
  for (const a of ordered) {
    const entry = cfg[a.provider];
    if (!entry?.enabled || entry.mode === "disabled") {
      tried.push(`${a.provider}:disabled`);
      continue;
    }
    if (!keyed(env, a.provider)) {
      tried.push(`${a.provider}:no-key`);
      continue;
    }
    if (await kvGet(env, `cooldown:${a.provider}`)) {
      tried.push(`${a.provider}:cooldown`);
      continue;
    }
    if (a.provider === "gcp-gpu") {
      // Reached only when every other leg failed/skipped: they cannot
      // handle it. Policy still hard-gates on remaining free credit.
      try {
        const g = await gpuTick(env, { otherPoolCanHandle: false, queued: 1 });
        if (!g.on) {
          tried.push(`gcp-gpu:off(${String(g.reason)})`);
          continue;
        }
      } catch (e) {
        tried.push(`gcp-gpu:start-failed(${(e as Error).message.slice(0, 80)})`);
        continue;
      }
    }
    const spent = await meterGet(env, `spend:${today()}:${a.provider}`);
    if (spent + costUsd(a.provider, kind, estIn) > capUsd(env)) {
      tried.push(`${a.provider}:cap`);
      continue;
    }
    try {
      const { value, inTok, outTok } = await a.run();
      tried.push(`${a.provider}:ok`);
      const basis = inTok !== undefined ? "provider-usage" : "estimated";
      const cost = costUsd(a.provider, kind, inTok ?? estIn, outTok ?? 0);
      const id = uid();
      const rec: QueryRecord = {
        id,
        ts: new Date().toISOString(),
        kind,
        provider: a.provider,
        model: a.model,
        status: "ok",
        input_tokens: inTok ?? estIn,
        output_tokens: outTok ?? 0,
        cost_usd: cost,
        cost_basis: basis as QueryRecord["cost_basis"],
        latency_ms: Date.now() - t0,
        routing: tried,
        params: trimmed.value,
        meta: metaFor(id),
      };
      rec.cache_hit = false;
      rec.cacheable = Boolean(cache?.cacheable);
      await recordQuery(env, rec);
      if (cacheKey) {
        const entry: CacheEntry<T> = {
          value,
          provider: a.provider,
          model: a.model,
          ts: new Date().toISOString(),
          cacheable: true,
        };
        await kvPut(env, cacheKey, JSON.stringify(entry), 60 * 60 * 24 * (kind === "embed" ? 90 : 30));
      }
      if (a.provider === "gcp-gpu") await gpuUsed(env);
      return {
        value,
        provider: a.provider,
        model: a.model,
        tried,
        cost,
        query_id: rec.id,
        cache_hit: false,
        cacheable: Boolean(cache?.cacheable),
      };
    } catch (e) {
      last = e as Error;
      const status = e instanceof ProviderError ? e.status : 0;
      tried.push(`${a.provider}:failed(${status || "error"})`);
      if (status === 429) {
        await kvPut(env, `cooldown:${a.provider}`, "1", 300);
        await emitEvent(env, "pool.cooldown", `${a.provider} rate-limited, cooling down 5m; pool moved on`, { kind });
      }
    }
  }
  const id = uid();
  const rec: QueryRecord = {
    id,
    ts: new Date().toISOString(),
    kind,
    provider: "none",
    model: "none",
    status: "error",
    input_tokens: estIn,
    output_tokens: 0,
    cost_usd: 0,
    cost_basis: "estimated",
    latency_ms: Date.now() - t0,
    routing: tried,
    params: trimmed.value,
    error: last?.message,
    meta: metaFor(id),
  };
  await recordQuery(env, rec);
  throw new ProviderError(
    502,
    `all ${kind} providers unavailable (${tried.join(", ")}): ${last?.message ?? "none configured"}`,
  );
}

// --- provider legs -------------------------------------------------------------
async function httpJson(url: string, init: RequestInit, what: string): Promise<any> {
  const resp = await fetch(url, init);
  const body: any = await resp.json().catch(() => ({}));
  if (!resp.ok)
    throw new ProviderError(resp.status, `${what} HTTP ${resp.status}: ${JSON.stringify(body).slice(0, 200)}`);
  return body;
}
const bearer = (k?: string) => ({ "content-type": "application/json", authorization: `Bearer ${k ?? ""}` });

type Scored = { index: number; score: number }[];
const sortScored = (r: Scored) => r.sort((a, b) => b.score - a.score);

async function rerankWorkersAi(env: Env, query: string, docs: string[]) {
  const r = (await env.AI.run(
    "@cf/baai/bge-reranker-base" as never,
    {
      query,
      contexts: docs.map((text) => ({ text })),
      top_k: docs.length,
    } as never,
  )) as { response?: { id: number; score: number }[] };
  if (!r.response) throw new ProviderError(502, "workers-ai rerank returned no scores");
  return { value: sortScored(r.response.map((x) => ({ index: x.id, score: x.score }))) };
}
async function rerankCohere(env: Env, query: string, docs: string[]) {
  const r = await httpJson(
    "https://api.cohere.com/v2/rerank",
    {
      method: "POST",
      headers: bearer(env.COHERE_API_KEY),
      body: JSON.stringify({ model: "rerank-v3.5", query, documents: docs, top_n: docs.length }),
    },
    "cohere rerank",
  );
  if (!r.results) throw new ProviderError(502, "cohere rerank returned no results");
  return {
    value: sortScored(r.results.map((x: any) => ({ index: x.index, score: x.relevance_score }))),
    inTok: r.meta?.billed_units?.search_units ? r.meta.billed_units.search_units * 1000 : undefined,
  };
}
async function rerankVoyage(env: Env, query: string, docs: string[]) {
  const r = await httpJson(
    "https://api.voyageai.com/v1/rerank",
    {
      method: "POST",
      headers: bearer(env.VOYAGE_API_KEY),
      body: JSON.stringify({ query, documents: docs, model: "rerank-3-lite" }),
    },
    "voyage rerank",
  );
  if (!r.data) throw new ProviderError(502, "voyage rerank returned no data");
  return {
    value: sortScored(r.data.map((x: any) => ({ index: x.index, score: x.relevance_score }))),
    inTok: r.usage?.total_tokens,
  };
}

async function embedAtlas(env: Env, texts: string[]) {
  const base = env.SERVICE_BASE ?? "https://atlas-search.security.cab";
  const out: number[][] = [];
  for (const query of texts) {
    const r = await httpJson(
      `${base}/v1/embed`,
      {
        method: "POST",
        headers: {
          "content-type": "application/json",
          authorization: `Bearer ${env.SERVICE_TOKEN}`,
          "CF-Access-Client-Id": env.ACCESS_CLIENT_ID ?? "",
          "CF-Access-Client-Secret": env.ACCESS_CLIENT_SECRET ?? "",
        },
        body: JSON.stringify({ query }),
      },
      "atlas embed",
    );
    if (r.model !== ATLAS_MODEL || r.dims !== ATLAS_DIMS || r.vector?.length !== ATLAS_DIMS) {
      throw new ProviderError(
        502,
        `atlas embed returned wrong space (${r.model}/${r.dims}), expected ${ATLAS_MODEL}/${ATLAS_DIMS}`,
      );
    }
    out.push(r.vector);
  }
  return { value: out };
}
async function embedWorkersAi(env: Env, texts: string[]) {
  const r = (await env.AI.run("@cf/baai/bge-m3" as never, { text: texts } as never)) as { data?: number[][] };
  if (!r.data?.length) throw new ProviderError(502, "workers-ai embed returned no vectors");
  return { value: r.data };
}
async function embedCohere(env: Env, texts: string[]) {
  const r = await httpJson(
    "https://api.cohere.com/v2/embed",
    {
      method: "POST",
      headers: bearer(env.COHERE_API_KEY),
      body: JSON.stringify({ model: "embed-v4.0", texts, input_type: "search_document", embedding_types: ["float"] }),
    },
    "cohere embed",
  );
  const v = r.embeddings?.float;
  if (!v?.length) throw new ProviderError(502, "cohere embed returned no vectors");
  return { value: v as number[][], inTok: r.meta?.billed_units?.input_tokens };
}
async function embedOpenAi(env: Env, texts: string[]) {
  const r = await httpJson(
    "https://api.openai.com/v1/embeddings",
    {
      method: "POST",
      headers: bearer(env.OPENAI_API_KEY),
      body: JSON.stringify({ model: "text-embedding-3-small", input: texts }),
    },
    "openai embed",
  );
  if (!r.data?.length) throw new ProviderError(502, "openai embed returned no vectors");
  return { value: r.data.map((x: any) => x.embedding) as number[][], inTok: r.usage?.prompt_tokens };
}
async function embedVoyage(env: Env, texts: string[]) {
  const r = await httpJson(
    "https://api.voyageai.com/v1/embeddings",
    {
      method: "POST",
      headers: bearer(env.VOYAGE_API_KEY),
      body: JSON.stringify({ input: texts, model: "voyage-4-lite" }),
    },
    "voyage embed",
  );
  if (!r.data?.length) throw new ProviderError(502, "voyage embed returned no vectors");
  return { value: r.data.map((x: any) => x.embedding) as number[][], inTok: r.usage?.total_tokens };
}

export interface DecisionBody {
  state: unknown;
  questions: Record<string, { type: string; instructions: string; criteria?: unknown }>;
  quality?: "fast" | "precision";
}
async function decisionClef(env: Env, body: DecisionBody, model: "clef-flash" | "clef") {
  const r = (await env.AI.run(
    `@cf/cloudflare/${model}` as never,
    {
      model,
      state: body.state,
      questions: body.questions,
    } as never,
  )) as { answers?: unknown };
  if (!r.answers) throw new ProviderError(502, `${model} returned no answers`);
  return { value: r.answers };
}
async function decisionJev(env: Env, body: DecisionBody) {
  const r = await httpJson(
    "https://api.typesafe.ai/v1/systemone",
    {
      method: "POST",
      headers: bearer(env.JEV_API_KEY),
      body: JSON.stringify({ model: "jev-latest", state: body.state, questions: body.questions }),
    },
    "jev decision",
  );
  if (!r.answers) throw new ProviderError(502, "jev returned no answers");
  return { value: r.answers, inTok: r.usage?.input_tokens ?? r.usage?.total_tokens };
}
const decisionPrompt = (body: DecisionBody) =>
  `State: ${JSON.stringify(body.state)}\nQuestions: ${JSON.stringify(body.questions)}\n` +
  `Answer each question as JSON only: {"answers": {"<id>": {"choice": "<option or null>", "probability": <0..1>}}}. ` +
  `For noul questions probability is P(yes); for score, choice is the level label.`;
function parseAnswers(text: string): unknown {
  const cleaned = text.replace(/^```(?:json)?\s*|\s*```$/g, "");
  const v = JSON.parse(cleaned) as { answers?: unknown };
  return v.answers ?? v;
}
/** OpenAI-compatible chat decision (OpenAI, Groq, Mistral, OpenCode Zen). */
async function decisionChat(
  url: string,
  headers: Record<string, string>,
  model: string,
  body: DecisionBody,
  what: string,
) {
  const r = await httpJson(
    url,
    {
      method: "POST",
      headers,
      body: JSON.stringify({ model, messages: [{ role: "user", content: decisionPrompt(body) }], temperature: 0 }),
    },
    what,
  );
  const text = r.choices?.[0]?.message?.content;
  if (!text) throw new ProviderError(502, `${what} returned no text`);
  return { value: parseAnswers(text), inTok: r.usage?.prompt_tokens, outTok: r.usage?.completion_tokens };
}
async function decisionAnthropic(env: Env, body: DecisionBody) {
  const r = await httpJson(
    "https://api.anthropic.com/v1/messages",
    {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-api-key": env.ANTHROPIC_API_KEY ?? "",
        "anthropic-version": "2023-06-01",
      },
      body: JSON.stringify({
        model: "claude-haiku-4-5",
        max_tokens: 1024,
        messages: [{ role: "user", content: decisionPrompt(body) }],
      }),
    },
    "anthropic decision",
  );
  const text = r.content?.find((c: any) => c.type === "text")?.text;
  if (!text) throw new ProviderError(502, "anthropic decision returned no text");
  return { value: parseAnswers(text), inTok: r.usage?.input_tokens, outTok: r.usage?.output_tokens };
}
async function decisionOpencode(env: Env, body: DecisionBody) {
  // One leg per account key; pool accounts in order, first success wins.
  let last: Error | null = null;
  for (const key of opencodeKeys(env)) {
    try {
      return await decisionChat(
        "https://opencode.ai/zen/v1/chat/completions",
        { ...bearer(key), "user-agent": "opencode/1.17.0" },
        "big-pickle",
        body,
        "opencode decision",
      );
    } catch (e) {
      last = e as Error;
    }
  }
  throw last ?? new ProviderError(503, "opencode: no account keys");
}
async function decisionGemini(env: Env, body: DecisionBody) {
  // Present but DISABLED by pool/env gate; never selected by default.
  const r = await httpJson(
    "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash-lite:generateContent",
    {
      method: "POST",
      headers: { "content-type": "application/json", "x-goog-api-key": env.GEMINI_API_KEY ?? "" },
      body: JSON.stringify({
        contents: [{ parts: [{ text: decisionPrompt(body) }] }],
        generationConfig: { responseMimeType: "application/json" },
      }),
    },
    "gemini decision",
  );
  const text = r.candidates?.[0]?.content?.parts?.[0]?.text;
  if (!text) throw new ProviderError(502, "gemini decision returned no text");
  return {
    value: parseAnswers(text),
    inTok: r.usageMetadata?.promptTokenCount,
    outTok: r.usageMetadata?.candidatesTokenCount,
  };
}

// GCP GPU legs: same shapes as other providers; embed must serve the
// exact Atlas space or it is refused like any wrong-space vector.
async function rerankGcpGpu(env: Env, query: string, docs: string[]) {
  const model = pickGpuModel(gpuModels(env), gpuFreeCreditsUsd(env));
  const r = await httpJson(
    `${env.GCP_GPU_ENDPOINT}/v1/rerank`,
    {
      method: "POST",
      headers: bearer(env.GCP_GPU_TOKEN),
      body: JSON.stringify({ model: model.id, query, documents: docs }),
    },
    "gcp gpu rerank",
  );
  const rows = r.results ?? r.data;
  if (!rows?.length) throw new ProviderError(502, "gcp gpu rerank returned no results");
  return { value: sortScored(rows.map((x: any) => ({ index: x.index, score: x.score ?? x.relevance_score }))) };
}
async function embedGcpGpu(env: Env, texts: string[]) {
  const r = await httpJson(
    `${env.GCP_GPU_ENDPOINT}/v1/embeddings`,
    {
      method: "POST",
      headers: bearer(env.GCP_GPU_TOKEN),
      body: JSON.stringify({ model: ATLAS_MODEL, input: texts }),
    },
    "gcp gpu embed",
  );
  const v = r.vectors ?? r.embeddings ?? r.data?.map((x: any) => x.embedding);
  if (
    r.model !== ATLAS_MODEL ||
    !Array.isArray(v) ||
    v.length !== texts.length ||
    v.some((x: number[]) => x?.length !== ATLAS_DIMS)
  ) {
    throw new ProviderError(
      502,
      `gcp gpu embed returned wrong space (${r.model}), expected ${ATLAS_MODEL}/${ATLAS_DIMS}`,
    );
  }
  return { value: v as number[][] };
}
async function decisionGcpGpu(env: Env, body: DecisionBody) {
  const model = pickGpuModel(gpuModels(env), gpuFreeCreditsUsd(env), body.quality === "precision" ? 2 : 0);
  return decisionChat(
    `${env.GCP_GPU_ENDPOINT}/v1/chat/completions`,
    bearer(env.GCP_GPU_TOKEN),
    model.id,
    body,
    "gcp gpu decision",
  );
}

// --- search preprocess / rerank (Luna, Drew 2027-01-02) ----------------------
// /decision's contract is {state, questions} -> {answers} with no
// model/effort/prompt pin, so Luna search gets its own doors:
// POST /search/preprocess (ai:decision) rewrites NL into
// {terms, kind, labels}; POST /search/rerank (ai:rerank) reorders
// top-N ids. Both pin gpt-6-luna at reasoning effort low on OpenAI
// as a single-attempt pool leg (metering/cap/cooldown still apply)
// and fall back deterministically on any failure — preprocess to
// the synonym/filler rules mirrored from colab/search_query.py,
// rerank to identity order. Fallback is named in the response,
// never silent. Rerank never filters: unknown ids drop, missing
// ids append in original order.
export const LUNA_MODEL = "gpt-6-luna";
export const LUNA_EFFORT = "low";
export const SEARCH_TOPIC_LABELS = [
  "auth",
  "billing",
  "build",
  "ci",
  "cli",
  "config",
  "crypto",
  "data",
  "deploy",
  "docs",
  "frontend",
  "infra",
  "mcp",
  "networking",
  "pki",
  "queue",
  "secrets",
  "storage",
  "testing",
  "ui",
  "worker",
];
const SEARCH_LABEL_SYNONYMS: Record<string, string> = {
  login: "auth",
  authentication: "auth",
  oauth: "auth",
  certificate: "pki",
  certificates: "pki",
  tls: "crypto",
  encryption: "crypto",
  database: "storage",
  deploy: "deploy",
  deployment: "deploy",
  tests: "testing",
  test: "testing",
  pipeline: "ci",
  frontend: "frontend",
  interface: "ui",
};
const SEARCH_FILLER = new Set([
  "the",
  "a",
  "an",
  "where",
  "is",
  "are",
  "how",
  "does",
  "do",
  "find",
  "show",
  "me",
  "in",
  "of",
  "for",
  "to",
  "what",
  "which",
]);
export interface SearchIntent {
  terms: string[];
  kind: string;
  labels: string[];
}
export function deterministicPreprocess(text: string): SearchIntent {
  const words = text.toLowerCase().match(/[a-z0-9_./-]+/g) ?? [];
  const kind = words.some((w) => ["folder", "directory", "directories", "folders"].includes(w))
    ? "dir"
    : words.some((w) => ["file", "files", "function", "class"].includes(w))
      ? "file"
      : "both";
  const terms: string[] = [];
  const labels: string[] = [];
  for (const w of words) {
    if (SEARCH_FILLER.has(w) || ["folder", "directory", "file", "files"].includes(w)) continue;
    const label = SEARCH_LABEL_SYNONYMS[w];
    if (label && !labels.includes(label)) labels.push(label);
    terms.push(w);
  }
  return { terms, kind, labels };
}
function parseJsonLoose(text: string): any {
  const cleaned = text.replace(/^```(?:json)?\s*|\s*```$/g, "");
  const start = Math.min(...["{", "["].map((c) => cleaned.indexOf(c)).filter((i) => i >= 0));
  const end = Math.max(cleaned.lastIndexOf("}"), cleaned.lastIndexOf("]"));
  if (!Number.isFinite(start) || end < start) throw new Error("luna returned no JSON");
  return JSON.parse(cleaned.slice(start, end + 1));
}
async function lunaChat(env: Env, prompt: string) {
  const r = await httpJson(
    "https://api.openai.com/v1/chat/completions",
    {
      method: "POST",
      headers: bearer(env.OPENAI_API_KEY),
      body: JSON.stringify({
        model: LUNA_MODEL,
        reasoning_effort: LUNA_EFFORT,
        messages: [{ role: "user", content: prompt }],
      }),
    },
    "luna search",
  );
  const text = r.choices?.[0]?.message?.content;
  if (!text) throw new ProviderError(502, "luna search returned no text");
  return {
    value: parseJsonLoose(text),
    inTok: r.usage?.prompt_tokens,
    outTok: r.usage?.completion_tokens,
  };
}
async function searchPreprocess(env: Env, text: string, labels: string[]) {
  const allowed = labels.length ? labels : SEARCH_TOPIC_LABELS;
  const prompt =
    `Rewrite this search request as JSON {terms:[],kind:"file|dir|both",labels:[]} ` +
    `using ONLY labels from: ${allowed.join(",")}. Reply ONLY JSON.\n${text}`;
  const r = await lunaChat(env, prompt);
  const v = r.value as Partial<SearchIntent>;
  const intent: SearchIntent = {
    terms: Array.isArray(v.terms) ? v.terms.map(String).filter(Boolean) : [],
    kind: ["file", "dir", "both"].includes(String(v.kind)) ? String(v.kind) : "both",
    labels: Array.isArray(v.labels) ? v.labels.map(String).filter((l) => allowed.includes(l)) : [],
  };
  if (!intent.terms.length && !intent.labels.length)
    throw new ProviderError(502, "luna preprocess returned empty intent");
  return { value: intent, inTok: r.inTok, outTok: r.outTok };
}
async function searchRerank(env: Env, query: string, docs: { id: string; summary: string }[]) {
  const prompt =
    `Rank these search results for the query. Reply ONLY a JSON array of ids, best first.\n` +
    `Query: ${query}\n` +
    docs.map((d) => `${d.id}: ${d.summary.slice(0, 300)}`).join("\n");
  const r = await lunaChat(env, prompt);
  if (!Array.isArray(r.value)) throw new ProviderError(502, "luna rerank returned no id array");
  const known = new Set(docs.map((d) => d.id));
  const order: string[] = [];
  for (const id of r.value.map(String)) {
    if (known.has(id) && !order.includes(id)) order.push(id);
  }
  for (const d of docs) if (!order.includes(d.id)) order.push(d.id);
  return { value: order, inTok: r.inTok, outTok: r.outTok };
}

// --- aggregated venues search (ID + Atlas + graph, #37553) -------------------
// One POST /search/venues fans out to every venue (default all),
// Luna-preprocesses (deterministic fallback), fuses with RRF
// (k=10, the eval-tested production params) + ubiquitous-term
// dampening, optionally Luna-reranks top-N, stores+embeds the trace.
// Atlas is live via the atlas-search door (SERVICE_BASE, same door
// as /v1/embed). ID + graph venues are live HTTP doors here over the
// Atlas content shard (entities = ID, chunk co-occurrence = graph
// associations). Binary-local own/additional/peer graphs remain
// client-supplied venue_hits, explicit not_wired when absent.
// Client-supplied
// venue_hits (binary-local / peer graphs, Launchpad local index) are
// fused in as their venues. Heavy follow-up auto-queues held for
// Colab only when queue_heavy is set (manual release gate preserved).
export const SEARCH_VENUES = ["id", "atlas", "graph", "own_graph", "additional_graph", "peer_graph"] as const;
export type SearchVenue = (typeof SEARCH_VENUES)[number];
const VENUE_ALIASES: Record<string, SearchVenue> = {
  own: "own_graph",
  additional: "additional_graph",
  peer: "peer_graph",
};
export function normalizeVenue(name: string): SearchVenue | null {
  const v = VENUE_ALIASES[name.trim().toLowerCase()] ?? name.trim().toLowerCase();
  return (SEARCH_VENUES as readonly string[]).includes(v) ? (v as SearchVenue) : null;
}
export interface VenueHit {
  id: string;
  title: string;
  text: string;
  venue: SearchVenue;
  rank: number;
  score: number | null;
  url?: string | null;
}
export interface AggregatedHit {
  id: string;
  title: string;
  text: string;
  url: string | null;
  score: number;
  rrf_score: number;
  venues: SearchVenue[];
  ranks: Partial<Record<SearchVenue, number>>;
  /** Ranking signals: venues plus global-usage/personal-history/etc. */
  provenance: string[];
}
const searchTokens = (s: string) => s.toLowerCase().match(/[a-z0-9]+/g) ?? [];
export function aggregateVenues(
  byVenue: Partial<Record<SearchVenue, VenueHit[]>>,
  query: string,
  limit = 20,
  k = 10,
): AggregatedHit[] {
  const all: VenueHit[] = [];
  const byId = new Map<string, AggregatedHit>();
  for (const venue of SEARCH_VENUES) {
    for (const hit of byVenue[venue] ?? []) {
      all.push(hit);
      let agg = byId.get(hit.id);
      if (!agg) {
        agg = {
          id: hit.id,
          title: hit.title,
          text: hit.text,
          url: hit.url ?? null,
          score: 0,
          rrf_score: 0,
          venues: [],
          ranks: {},
          provenance: [],
        };
        byId.set(hit.id, agg);
      }
      if (!agg.title && hit.title) agg.title = hit.title;
      if (!agg.text && hit.text) agg.text = hit.text;
      const prev = agg.ranks[venue];
      if (prev === undefined || hit.rank < prev) {
        if (prev !== undefined) agg.rrf_score -= 1 / (k + prev);
        agg.ranks[venue] = hit.rank;
        agg.rrf_score += 1 / (k + hit.rank);
      }
      if (!agg.venues.includes(venue)) agg.venues.push(venue);
    }
  }
  // Ubiquitous-term dampening: a term in >=half the hits (license
  // attached everywhere) counts ~nothing; discriminative terms keep
  // weight. Mirrors pkgs/id-search aggregate.py term_weights.
  const weights = new Map<string, number>();
  const termSets = all.map((h) => new Set(searchTokens(`${h.title} ${h.text}`)));
  const denom = Math.log(1 + all.length / 2) || 1;
  for (const term of new Set(searchTokens(query))) {
    if (!all.length) {
      weights.set(term, 1);
      continue;
    }
    const df = termSets.filter((s) => s.has(term)).length;
    let w = Math.log(1 + all.length / (1 + df)) / denom;
    if (df / all.length >= 0.5) w *= 0.1;
    weights.set(term, w);
  }
  for (const agg of byId.values()) {
    const matched = new Set(searchTokens(`${agg.title} ${agg.text}`));
    let boost = 0;
    for (const [term, w] of weights) if (matched.has(term)) boost += w;
    agg.score = agg.rrf_score * (1 + boost);
    agg.venues.sort((a, b) => SEARCH_VENUES.indexOf(a) - SEARCH_VENUES.indexOf(b));
    agg.provenance = [...agg.venues]; // venues are the base ranking signals
  }
  return [...byId.values()].sort((a, b) => b.score - a.score || a.id.localeCompare(b.id)).slice(0, limit);
}
const DOW_NAMES = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
export function classifySearchQuery(text: string, now = new Date()) {
  const t = text.trim();
  let type = "text";
  let year: number | null = null,
    month: number | null = null,
    day: number | null = null,
    hour: number | null = null,
    minute: number | null = null,
    dow: number | null = null;
  const dm = t.match(/\b(\d{4})-(\d{1,2})-(\d{1,2})\b/);
  if (dm) {
    const d = new Date(Date.UTC(+dm[1], +dm[2] - 1, +dm[3]));
    if (d.getUTCFullYear() === +dm[1] && d.getUTCMonth() === +dm[2] - 1 && d.getUTCDate() === +dm[3]) {
      year = +dm[1];
      month = +dm[2];
      day = +dm[3];
      dow = (d.getUTCDay() + 6) % 7;
      type = "date";
    }
  }
  const tm = t.match(/\b(\d{1,2}):(\d{2})\s*([AaPp][Mm])?\b/);
  if (tm) {
    let h = +tm[1];
    const mi = +tm[2];
    if (tm[3]?.toLowerCase() === "pm" && h < 12) h += 12;
    if (tm[3]?.toLowerCase() === "am" && h === 12) h = 0;
    if (h <= 23 && mi <= 59) {
      hour = h;
      minute = mi;
      type = type === "date" ? "datetime" : "time";
    }
  }
  if (dow === null) {
    const wm = t.toLowerCase().match(/\b(monday|tuesday|wednesday|thursday|friday|saturday|sunday)\b/);
    if (wm) {
      dow = DOW_NAMES.indexOf(wm[1]);
      if (type === "text") type = "weekday";
    }
  }
  if (type === "text") {
    if (!t) type = "empty";
    else if (/^https?:\/\/\S+$/.test(t)) type = "url";
    else if (/^[A-Za-z][\w.-]*[:/][\w./-]+$/.test(t)) type = "id";
    else if (!Number.isNaN(Number(t))) type = "number";
  }
  const utc = {
    year: now.getUTCFullYear(),
    month: now.getUTCMonth() + 1,
    day: now.getUTCDate(),
    hour: now.getUTCHours(),
    minute: now.getUTCMinutes(),
    dow: (now.getUTCDay() + 6) % 7,
  };
  return {
    type,
    year,
    month,
    day,
    hour,
    minute,
    dow,
    dow_name: dow === null ? null : DOW_NAMES[dow],
    requested_at_utc: { ...utc, dow_name: DOW_NAMES[utc.dow] },
  };
}
export function requestorContext(req: Request, body: Record<string, unknown>) {
  const r = (body.requestor ?? {}) as Record<string, any>;
  const profile = (r.profile ?? {}) as Record<string, unknown>;
  const browser = (r.browser ?? {}) as Record<string, unknown>;
  const cf = ((req as any).cf ?? {}) as Record<string, unknown>;
  const ip_geo = {
    country: cf.country ?? null,
    state: cf.region ?? null,
    city: cf.city ?? null,
    tz: cf.timezone ?? null,
  };
  const primary_tz = (profile.tz as string) || (browser.tz as string) || (ip_geo.tz as string) || null;
  const primary_tz_source = profile.tz ? "profile" : browser.tz ? "browser" : ip_geo.tz ? "ip_geo" : null;
  const ipLoc = [ip_geo.city, ip_geo.state, ip_geo.country].filter(Boolean).join(", ") || null;
  return {
    id: String(r.id ?? "anonymous"),
    profile,
    browser,
    ip_geo,
    primary: {
      tz: primary_tz,
      tz_source: primary_tz_source,
      location: (profile.location as string) || ipLoc,
      location_source: profile.location ? "profile" : ipLoc ? "ip_geo" : null,
    },
  };
}
async function searchAtlasVenue(env: Env, query: string, limit: number): Promise<VenueHit[]> {
  const base = env.SERVICE_BASE ?? "https://atlas-search.security.cab";
  const r = await httpJson(
    `${base}/v1/search`,
    {
      method: "POST",
      headers: {
        "content-type": "application/json",
        authorization: `Bearer ${env.SERVICE_TOKEN ?? ""}`,
        "CF-Access-Client-Id": env.ACCESS_CLIENT_ID ?? "",
        "CF-Access-Client-Secret": env.ACCESS_CLIENT_SECRET ?? "",
      },
      body: JSON.stringify({ query, k: limit }),
    },
    "atlas venue search",
  );
  const results = r.result?.envelope?.results ?? r.results ?? r.hits ?? [];
  if (!Array.isArray(results)) throw new ProviderError(502, "atlas venue returned no results array");
  return results.slice(0, limit).map((x: any, i: number) => ({
    id: String(x.id ?? x.chunk_id ?? x.session_id ?? `atlas-${i}`),
    title: String(x.title ?? x.session_id ?? (x.chunk_id != null ? `chunk ${x.chunk_id}` : "")),
    text: String(x.text ?? x.snippet ?? "").slice(0, 2000),
    venue: "atlas" as const,
    rank: i + 1,
    score: typeof x.score === "number" ? x.score : null,
    url: x.url ?? null,
  }));
}

// --- ID + graph venue doors (#37553) ---------------------------------------
// ID venue: entity directory search (identity/apps/users/orgs/tools)
// over Atlas content shard `entities`. Graph venue: matched entities
// plus association neighbors co-occurring in chunks
// (`chunk_entity_links` self-join, edge weight = shared chunks).
async function tursoQuery(env: Env, sql: string, args: unknown[]): Promise<Record<string, unknown>[]> {
  const token = env.TURSO_CONTENT_TOKEN ?? env.TURSO_ATLAS_TOKEN;
  if (!token) throw new ProviderError(503, "id/graph venues not configured: no Turso content token");
  const host = env.ATLAS_CONTENT_HOST ?? "atlas-core-internal-content-dezren39.aws-us-east-1.turso.io";
  const arg = (v: unknown) =>
    v === null
      ? { type: "null" }
      : typeof v === "number" && Number.isInteger(v)
        ? { type: "integer", value: String(v) }
        : typeof v === "number"
          ? { type: "float", value: v }
          : { type: "text", value: String(v) };
  const r = await fetch(`https://${host}/v2/pipeline`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify({ requests: [{ type: "execute", stmt: { sql, args: args.map(arg) } }, { type: "close" }] }),
  });
  const body: any = await r.json().catch(() => ({}));
  const res = body.results?.[0];
  if (!r.ok || res?.type === "error")
    throw new ProviderError(502, `turso content query HTTP ${r.status}: ${JSON.stringify(body).slice(0, 200)}`);
  const cols: string[] = (res.response.result.cols ?? []).map((c: any) => c.name);
  return (res.response.result.rows ?? []).map((row: any[]) =>
    Object.fromEntries(row.map((cell: any, i: number) => [cols[i], cell?.value ?? null])),
  );
}
const venueTerms = (q: string) => [...new Set(searchTokens(q))].filter((t) => t.length > 1).slice(0, 8);
async function searchIdVenue(env: Env, query: string, limit: number): Promise<VenueHit[]> {
  const terms = venueTerms(query);
  if (!terms.length) return [];
  const like = terms.map(() => "normalized LIKE ?").join(" OR ");
  const rows = await tursoQuery(
    env,
    `SELECT entity_id, entity_type, canonical, mention_chunks FROM entities
     WHERE ${like} ORDER BY mention_chunks DESC LIMIT ?`,
    [...terms.map((t) => `%${t}%`), limit],
  );
  return rows.map((x, i) => ({
    id: `entity:${x.entity_id}`,
    title: String(x.canonical ?? ""),
    text: `${x.entity_type} · mentioned in ${x.mention_chunks} chunks`,
    venue: "id" as const,
    rank: i + 1,
    score: Number(x.mention_chunks ?? 0),
    url: null,
  }));
}
async function searchGraphVenue(env: Env, query: string, limit: number): Promise<VenueHit[]> {
  const terms = venueTerms(query);
  if (!terms.length) return [];
  const like = terms.map(() => "m.normalized LIKE ?").join(" OR ");
  const rows = await tursoQuery(
    env,
    `SELECT n.entity_id AS entity_id, n.canonical AS canonical, n.entity_type AS entity_type,
            m.canonical AS via, COUNT(DISTINCT a.chunk_id) AS shared
     FROM entities m
     JOIN chunk_entity_links a ON a.entity_id = m.entity_id
     JOIN chunk_entity_links b ON b.chunk_id = a.chunk_id AND b.entity_id != m.entity_id
     JOIN entities n ON n.entity_id = b.entity_id
     WHERE ${like}
     GROUP BY n.entity_id, m.canonical
     ORDER BY shared DESC LIMIT ?`,
    [...terms.map((t) => `%${t}%`), limit],
  );
  const seen = new Set<string>();
  const hits: VenueHit[] = [];
  for (const x of rows) {
    const id = `entity:${x.entity_id}`;
    if (seen.has(id)) continue;
    seen.add(id);
    hits.push({
      id,
      title: String(x.canonical ?? ""),
      text: `${x.entity_type} · associated with ${x.via} in ${x.shared} shared chunks`,
      venue: "graph",
      rank: hits.length + 1,
      score: Number(x.shared ?? 0),
      url: null,
    });
  }
  return hits;
}

// --- streaming search: personalization, activity, split cache (#37553) ------
// Global result cached once (shared); personal layer cached per user on top,
// never inside the global entry. Activity is public by default and feeds
// global weights; private activity personalizes its owner only. Streaming is
// the default client path (SSE start/preprocess/venue/global/personal/final).
export const ACTIVITY_KINDS = [
  "click",
  "view",
  "interaction",
  "playtime",
  "score",
  "replay",
  "search",
  "app_open",
] as const;
export const ACTIVITY_KIND_WEIGHTS: Record<string, number> = {
  click: 1.0,
  view: 0.3,
  interaction: 0.6,
  playtime: 0.8,
  score: 0.5,
  replay: 0.7,
  search: 0.2,
  app_open: 0.4,
};
const GLOBAL_HALF_LIFE_S = 30 * 86400;
const PERSONAL_HALF_LIFE_S = 7 * 86400;
const GLOBAL_BOOST_SCALE = 0.02;
const PERSONAL_BOOST_SCALE = 0.05;
const VENUE_CACHE_TTL_S = 300;

export function activityContribution(kind: string, value = 1): number {
  const w = ACTIVITY_KIND_WEIGHTS[kind];
  return w === undefined ? 0 : w * Math.log1p(Math.max(0, Number(value) || 0));
}
export function decayFactor(ageSeconds: number, halfLifeSeconds: number): number {
  return 0.5 ** (Math.max(0, ageSeconds) / halfLifeSeconds);
}
export function normalizeWeightMap(raw: Record<string, number>): Record<string, number> {
  const peak = Math.max(0, ...Object.values(raw)) || 1;
  const out: Record<string, number> = {};
  for (const [id, w] of Object.entries(raw)) if (w > 0) out[id] = w / peak;
  return out;
}
const sortHits = (hits: AggregatedHit[]) => hits.sort((a, b) => b.score - a.score || a.id.localeCompare(b.id));
/** Apply aggregated public-usage weights BEFORE the personal layer. */
export function applyGlobalUsage(
  hits: AggregatedHit[],
  weights: Record<string, number>,
  scale = GLOBAL_BOOST_SCALE,
): AggregatedHit[] {
  return sortHits(
    hits.map((h) => {
      const b = (weights[h.id] ?? 0) * scale;
      if (!b) return h;
      return { ...h, score: h.score + b, provenance: [...(h.provenance ?? []), "global-usage"] };
    }),
  );
}
/** Apply the distinct per-user signals AFTER the global rerank. */
export function applyPersonalBoosts(
  hits: AggregatedHit[],
  signals: Record<string, Record<string, number>>,
): AggregatedHit[] {
  return sortHits(
    hits.map((h) => {
      let added = 0;
      const provenance = [...(h.provenance ?? [])];
      for (const [label, map] of Object.entries(signals)) {
        const v = map[h.id] ?? 0;
        if (v) {
          added += v;
          if (!provenance.includes(label)) provenance.push(label);
        }
      }
      return { ...h, score: h.score + added, provenance };
    }),
  );
}
export function sseFrame(event: string, data: unknown): string {
  return `event: ${event}\ndata: ${JSON.stringify(data)}\n\n`;
}
function sseResponse(events: AsyncGenerator<[string, Record<string, unknown>]>): Response {
  const enc = new TextEncoder();
  const stream = new ReadableStream({
    async start(controller) {
      try {
        for await (const [event, data] of events) controller.enqueue(enc.encode(sseFrame(event, data)));
      } catch (e) {
        const error = (e as Error).message;
        controller.enqueue(enc.encode(sseFrame("error", { stage: "stream", error })));
        controller.enqueue(enc.encode(sseFrame("final", { done: true, error })));
      } finally {
        controller.close();
      }
    },
  });
  return new Response(stream, {
    headers: { "content-type": "text/event-stream; charset=utf-8", "cache-control": "no-cache" },
  });
}

interface InlineActivity {
  item_id: string;
  kind: string;
  value: number;
  ts: number;
  visibility: string;
}
function parseInlineActivity(p: Record<string, unknown>, now: number): InlineActivity[] {
  const arr = Array.isArray(p.activity) ? (p.activity as Record<string, unknown>[]) : [];
  return arr
    .map((x) => ({
      item_id: String(x.item_id ?? ""),
      kind: String(x.kind ?? ""),
      value: Number(x.value ?? 1) || 0,
      ts: Number(x.ts ?? now),
      visibility: x.visibility === "private" ? "private" : "public",
    }))
    .filter((a) => a.item_id && ACTIVITY_KIND_WEIGHTS[a.kind] !== undefined);
}
const stringList = (v: unknown) => (Array.isArray(v) ? v.map(String).filter(Boolean) : []);
interface ActivityAggregate {
  item_id: string;
  weight: number;
  updated_at: number;
}
async function readActivityAggregates(
  env: Env,
  prefix: string,
  halfLifeSeconds: number,
  now: number,
): Promise<Record<string, number>> {
  if (!env.METER) return {};
  try {
    const { keys } = await env.METER.list({ prefix, limit: 1000 });
    const values = await Promise.all(keys.map((k) => env.METER!.get(k.name)));
    const raw: Record<string, number> = {};
    for (const v of values) {
      if (!v) continue;
      try {
        const a = JSON.parse(v) as ActivityAggregate;
        const age = (now - Number(a.updated_at ?? now)) / 1000;
        raw[String(a.item_id)] =
          (raw[String(a.item_id)] ?? 0) + Number(a.weight ?? 0) * decayFactor(age, halfLifeSeconds);
      } catch {
        /* skip corrupt entries */
      }
    }
    return raw;
  } catch {
    return {}; // fail soft: no KV/transient error never kills search
  }
}
async function readGlobalUsageWeights(
  env: Env,
  inline: InlineActivity[],
  explicit: Record<string, number>,
  now: number,
): Promise<Record<string, number>> {
  const raw = await readActivityAggregates(env, "activity:global:", GLOBAL_HALF_LIFE_S, now);
  for (const a of inline) {
    if (a.visibility !== "public") continue; // private never enters global weights
    raw[a.item_id] =
      (raw[a.item_id] ?? 0) +
      activityContribution(a.kind, a.value) * decayFactor((now - a.ts) / 1000, GLOBAL_HALF_LIFE_S);
  }
  for (const [id, w] of Object.entries(explicit)) {
    const v = Math.min(1, Math.max(0, Number(w) || 0));
    if (v > 0) raw[id] = Math.max(raw[id] ?? 0, v);
  }
  return normalizeWeightMap(raw);
}
async function personalSignals(
  env: Env,
  userId: string,
  inline: InlineActivity[],
  previous: string[],
  clicked: string[],
  history: string[],
  now: number,
): Promise<Record<string, Record<string, number>>> {
  const stored = await readActivityAggregates(
    env,
    `activity:personal:${encodeURIComponent(userId)}:`,
    PERSONAL_HALF_LIFE_S,
    now,
  );
  const historyMap: Record<string, number> = {};
  for (const [id, w] of Object.entries(stored)) historyMap[id] = (historyMap[id] ?? 0) + w * PERSONAL_BOOST_SCALE;
  for (const a of inline) {
    historyMap[a.item_id] =
      (historyMap[a.item_id] ?? 0) +
      activityContribution(a.kind, a.value) *
        decayFactor((now - a.ts) / 1000, PERSONAL_HALF_LIFE_S) *
        PERSONAL_BOOST_SCALE;
  }
  const previousMap: Record<string, number> = {};
  const clickMap: Record<string, number> = {};
  for (const id of previous) previousMap[id] = (previousMap[id] ?? 0) + 0.01;
  for (const id of clicked) clickMap[id] = (clickMap[id] ?? 0) + 0.01;
  for (const id of history) historyMap[id] = (historyMap[id] ?? 0) + 0.01;
  const signals: Record<string, Record<string, number>> = {};
  if (Object.keys(historyMap).length) signals["personal-history"] = historyMap;
  if (Object.keys(previousMap).length) signals["previous-search"] = previousMap;
  if (Object.keys(clickMap).length) signals["click"] = clickMap;
  return signals;
}
/** Cache keys: global = effective query+venues+limit+weights; personal adds user+history. */
export async function venueCacheKeys(input: {
  query: string;
  venues: string[];
  limit: number;
  weights: Record<string, number>;
  userId: string;
  previous: string[];
  clicked: string[];
  history: string[];
}): Promise<{ globalKey: string; personalKey: string }> {
  const weightsHash = await sha256hex(canonical(input.weights));
  const globalKey =
    "search:cache:g:" +
    (await sha256hex(
      canonical({
        q: input.query.toLowerCase().split(/\s+/).filter(Boolean).join(" "),
        venues: input.venues,
        limit: input.limit,
        w: weightsHash,
      }),
    ));
  const historyHash = await sha256hex(
    canonical({ previous: input.previous, clicked: input.clicked, history: input.history, w: input.weights }),
  );
  const personalKey =
    "search:cache:p:" + (await sha256hex(canonical({ user: input.userId, global: globalKey, h: historyHash })));
  return { globalKey, personalKey };
}
async function cacheRead<T>(env: Env, key: string): Promise<T | null> {
  if (!env.METER) return null;
  try {
    const raw = await env.METER.get(key);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as { value?: T };
    return parsed.value ?? (parsed as T);
  } catch {
    return null; // fail soft
  }
}
async function cacheWrite(env: Env, key: string, value: unknown): Promise<void> {
  if (!env.METER) return;
  try {
    await env.METER.put(key, JSON.stringify({ value }), { expirationTtl: VENUE_CACHE_TTL_S });
  } catch {
    /* fail soft */
  }
}
async function recordActivityAggregate(
  env: Env,
  key: string,
  itemId: string,
  contribution: number,
  now: number,
  halfLifeSeconds: number,
): Promise<void> {
  let weight = 0;
  try {
    const raw = await kvGet(env, key);
    if (raw) {
      const a = JSON.parse(raw) as ActivityAggregate;
      weight = Number(a.weight ?? 0) * decayFactor((now - Number(a.updated_at ?? now)) / 1000, halfLifeSeconds);
    }
  } catch {
    /* start clean */
  }
  weight += contribution;
  await kvPut(env, key, JSON.stringify({ item_id: itemId, weight, updated_at: now }), 60 * 86400);
}
const globalActivityKey = (itemId: string) => `activity:global:${encodeURIComponent(itemId)}`;
const personalActivityKey = (userId: string, itemId: string) =>
  `activity:personal:${encodeURIComponent(userId)}:${encodeURIComponent(itemId)}`;

// --- checks: provider health + Cloudflare API + free-tier rollover ------------
const HEALTH: Partial<Record<Provider, (env: Env) => Promise<string>>> = {
  cohere: async (env) => {
    await httpJson("https://api.cohere.com/v2/models", { headers: bearer(env.COHERE_API_KEY) }, "cohere check");
    return "models ok";
  },
  openai: async (env) => {
    await httpJson("https://api.openai.com/v1/models", { headers: bearer(env.OPENAI_API_KEY) }, "openai check");
    return "models ok";
  },
  anthropic: async (env) => {
    await httpJson(
      "https://api.anthropic.com/v1/models",
      {
        headers: { "x-api-key": env.ANTHROPIC_API_KEY ?? "", "anthropic-version": "2023-06-01" },
      },
      "anthropic check",
    );
    return "models ok";
  },
  groq: async (env) => {
    await httpJson("https://api.groq.com/openai/v1/models", { headers: bearer(env.GROQ_API_KEY) }, "groq check");
    return "models ok";
  },
  mistral: async (env) => {
    await httpJson("https://api.mistral.ai/v1/models", { headers: bearer(env.MISTRAL_API_KEY) }, "mistral check");
    return "models ok";
  },
  opencode: async (env) => {
    const r = await httpJson(
      "https://opencode.ai/zen/v1/models",
      { headers: bearer(opencodeKeys(env)[0]) },
      "opencode check",
    );
    const free = (r.data ?? []).filter((m: any) => String(m.id).includes("free") || m.id === "big-pickle").length;
    return `models ok, ${free} free models listed, ${opencodeKeys(env).length} account key(s)`;
  },
  voyage: async (env) => {
    await httpJson("https://api.voyageai.com/v1/models", { headers: bearer(env.VOYAGE_API_KEY) }, "voyage check");
    return "models ok";
  },
  // Never wake the GPU for a health check: cold instance bills
  // ~10 idle minutes. Configured-ness is the check.
  "gcp-gpu": async () => "endpoint configured (not probed: probing would wake and bill the GPU)",
};
/** Cloudflare-based check where the API makes it possible. */
async function cloudflareCheck(env: Env): Promise<string> {
  if (!env.CF_API_TOKEN || !env.CF_ACCOUNT_ID) return "not configured (CF_API_TOKEN/CF_ACCOUNT_ID)";
  const r = await httpJson(
    `https://api.cloudflare.com/client/v4/accounts/${env.CF_ACCOUNT_ID}/ai/models/search?per_page=1`,
    { headers: bearer(env.CF_API_TOKEN) },
    "cloudflare ai check",
  );
  return r.success ? "Workers AI catalog reachable via Cloudflare API" : "Cloudflare API returned success=false";
}

export async function runChecks(env: Env): Promise<Record<string, unknown>> {
  const cfg = await poolConfig(env);
  const providers: Record<string, unknown> = {};
  for (const p of Object.keys(DEFAULT_POOL) as Provider[]) {
    const entry = cfg[p];
    let status: string;
    if (!entry.enabled) status = "disabled";
    else if (!keyed(env, p)) status = "no-key (Drew-hands: add secret)";
    else if (HEALTH[p]) {
      try {
        status = await HEALTH[p]!(env);
      } catch (e) {
        status = `check failed: ${(e as Error).message}`;
      }
    } else status = "keyed (no cheap health endpoint; proven on use)";
    providers[p] = { ...entry, keyed: keyed(env, p), status, free_tier: FREE_TIERS[p] ?? null };
  }
  // Free-tier rollover detection: period key changed since last check.
  const rolled: string[] = [];
  for (const [p, ft] of Object.entries(FREE_TIERS)) {
    if (ft.period === "pool") continue;
    const key = `freetier:${p}:${ft.period}`;
    const cur = periodKey(ft.period);
    const prev = await kvGet(env, key);
    if (prev && prev !== cur) {
      rolled.push(p);
      await emitEvent(env, "freetier.rollover", `${p} free tier rolled (${ft.period}): ${ft.allowance}`, {
        provider: p,
        period: ft.period,
        from: prev,
        to: cur,
      });
    }
    await kvPut(env, key, cur);
  }
  const gst = await gpuState(env);
  providers["gcp-gpu"] = {
    ...(providers["gcp-gpu"] as object),
    on: gst.on,
    model: gst.model ?? null,
    spend_month_usd: gst.spend_month_usd,
    free_remaining_usd: gpuFreeCreditsUsd(env) - gst.spend_month_usd,
  };
  let cf = "";
  try {
    cf = await cloudflareCheck(env);
  } catch (e) {
    cf = `check failed: ${(e as Error).message}`;
  }
  // Auto-invalidate cache when Atlas changes (service version probe).
  let atlasVersion = "";
  try {
    const base = env.SERVICE_BASE ?? "https://atlas-search.security.cab";
    const r = await fetch(`${base}/version`);
    atlasVersion = (await r.text()).slice(0, 200);
    const prev = await kvGet(env, "atlas:version");
    if (prev && atlasVersion && prev !== atlasVersion) {
      await clearCache(env, "embed", `Atlas version changed`);
      await clearCache(env, "rerank", `Atlas version changed`);
    }
    if (atlasVersion) await kvPut(env, "atlas:version", atlasVersion);
  } catch {
    /* probe is best-effort */
  }
  return {
    providers,
    cloudflare: cf,
    rolled_over: rolled,
    atlas_version: atlasVersion || null,
    checked_at: new Date().toISOString(),
  };
}

// --- batch (submit/retrieve over the same pools) -------------------------------
interface BatchJob {
  id: string;
  state: "accumulating" | "held" | "queued" | "claimed" | "done" | "failed";
  created_at: string;
  items: { id: string; kind: Kind; payload: any }[];
  results?: Record<string, unknown>;
  error?: string;
  /** "colab" = external runner claims via /batch/claim (Drew 2027-01-02). */
  target?: "pool" | "colab";
  claimed_by?: string;
  /** SHA-256 hex of the claim token; the token itself is never stored. */
  claim_token_hash?: string;
  lease_expires_at?: string;
  /** Manual-trigger gate (Drew 2027-01-02): colab jobs land "held"
   * and are claimable only after an explicit ai:admin release. */
  released_by?: string;
  released_at?: string;
  completed_by?: string;
  completed_at?: string;
}
const BATCH_TTL = 60 * 60 * 24 * 7;
async function saveBatch(env: Env, job: BatchJob): Promise<void> {
  await kvPut(env, `batch:${job.id}`, JSON.stringify(job), BATCH_TTL);
}
/** Public view: never leak the claim-token hash. */
function batchView(job: BatchJob): BatchJob {
  const { claim_token_hash: _h, ...rest } = job;
  return rest as BatchJob;
}
async function runKind(env: Env, kind: Kind, payload: any): Promise<unknown> {
  // Reuse route handlers by direct dispatch through fetch().
  const path = kind === "rerank" ? "/rerank" : kind === "embed" ? "/embed" : "/decision";
  const token = Object.keys(tokenTable(env))[0] ?? "";
  const resp = await worker.fetch(
    new Request(`https://ai-router.internal${path}`, {
      method: "POST",
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      body: JSON.stringify(payload),
    }),
    env,
  );
  const body = await resp.json();
  if (!resp.ok) throw new ProviderError(resp.status, JSON.stringify(body).slice(0, 300));
  return body;
}
async function processBatch(env: Env, job: BatchJob): Promise<BatchJob> {
  const results: Record<string, unknown> = {};
  for (const item of job.items) {
    try {
      results[item.id] = await runKind(env, item.kind, item.payload);
    } catch (e) {
      results[item.id] = { error: (e as Error).message };
    }
  }
  job.state = "done";
  job.results = results;
  await saveBatch(env, job);
  return job;
}

async function gpuTuningConfig(env: Env): Promise<GpuTuningConfig> {
  const raw = await kvGet(env, "gpu:tuning");
  let cfg = { ...DEFAULT_GPU_TUNING };
  if (raw) {
    try {
      cfg = { ...cfg, ...(JSON.parse(raw) as Partial<GpuTuningConfig>) };
    } catch {
      /* defaults */
    }
  }
  cfg.max_runtime_seconds = Math.min(cfg.max_runtime_seconds || 1800, 1800);
  return cfg;
}

// --- routes ---------------------------------------------------------------------
async function bodyJson(req: Request): Promise<Record<string, unknown>> {
  try {
    const v = (await req.json()) as unknown;
    if (typeof v !== "object" || v === null) throw new Error("not object");
    return v as Record<string, unknown>;
  } catch {
    throw new ProviderError(400, "request body must be a JSON object");
  }
}
async function listKv(env: Env, prefix: string, limit: number): Promise<unknown[]> {
  if (!env.METER) return [];
  const { keys } = await env.METER.list({ prefix, limit: 1000 });
  const names = keys
    .map((k) => k.name)
    .sort()
    .reverse()
    .slice(0, limit);
  const values = await Promise.all(names.map((n) => env.METER!.get(n)));
  const out: unknown[] = [];
  for (const v of values) {
    if (v) {
      try {
        out.push(JSON.parse(v));
      } catch {
        /* skip */
      }
    }
  }
  return out;
}

interface VenueOutcome {
  venue: SearchVenue;
  status: Record<string, unknown>;
  hits: VenueHit[];
}
async function searchOneVenue(env: Env, venue: SearchVenue, query: string, limit: number): Promise<VenueOutcome> {
  try {
    if (venue === "atlas") {
      const hits = await searchAtlasVenue(env, query, limit);
      return { venue, status: { status: "ok", hits: hits.length }, hits };
    }
    if (venue === "id" || venue === "graph") {
      const hits = venue === "id" ? await searchIdVenue(env, query, limit) : await searchGraphVenue(env, query, limit);
      return { venue, status: { status: "ok", hits: hits.length }, hits };
    }
    return {
      venue,
      status: {
        status: "not_wired",
        note: "binary-local venue; supply venue_hits from the binary/Launchpad local index",
      },
      hits: [],
    };
  } catch (e) {
    return { venue, status: { status: "error", error: (e as Error).message.slice(0, 200) }, hits: [] };
  }
}
async function rerankStage(
  env: Env,
  b: Record<string, unknown>,
  query: string,
  results: AggregatedHit[],
  scopes: string[],
  keyName: string,
): Promise<{ results: AggregatedHit[]; rerank: Record<string, unknown> }> {
  if (results.length <= 1) return { results, rerank: { applied: false } };
  const head = results.slice(0, 20);
  try {
    const r = await pool(
      env,
      "rerank",
      estTokens(query + head.map((h) => h.text).join(" ")),
      b,
      [
        {
          provider: "openai",
          model: LUNA_MODEL,
          run: () =>
            searchRerank(
              env,
              query,
              head.map((h) => ({ id: h.id, summary: h.title || h.text })),
            ),
        },
      ],
      { keyParams: { search: keyName, query, ids: head.map((h) => h.id) }, cacheable: isCacheable(b) },
      scopes,
    );
    const byId = new Map(results.map((h) => [h.id, h]));
    const ordered = r.value.map((id) => byId.get(id)).filter(Boolean) as AggregatedHit[];
    return {
      results: [...ordered, ...results.filter((h) => !r.value.includes(h.id))],
      rerank: { applied: true, provider: r.provider, model: r.model, effort: LUNA_EFFORT, fallback: false },
    };
  } catch (e) {
    return {
      results,
      rerank: {
        applied: false,
        provider: "deterministic-fallback",
        model: "identity",
        fallback: true,
        error: (e as Error).message.slice(0, 160),
      },
    };
  }
}
/** Streaming is the default: yield each stage as it completes. A failing
 * venue errors in-band in its own event and later stages still run. */
async function* runVenueSearch(
  env: Env,
  req: Request,
  ctx: ExecutionContext | undefined,
  b: Record<string, unknown>,
  scopes: string[],
): AsyncGenerator<[string, Record<string, unknown>]> {
  const query = String(b.query ?? b.text ?? "");
  const limit = typeof b.limit === "number" ? Math.max(1, Math.min(100, b.limit)) : 20;
  const requested: SearchVenue[] = Array.isArray(b.venues)
    ? [...new Set(b.venues.map((v) => normalizeVenue(String(v))).filter(Boolean) as SearchVenue[])]
    : [...SEARCH_VENUES];
  const classification = classifySearchQuery(query);
  const requestor = requestorContext(req, b);
  const userId = String(b.user_id ?? requestor.id ?? "anonymous");
  const now = Date.now();
  const personalization = (b.personalization ?? {}) as Record<string, unknown>;
  const inline = parseInlineActivity(personalization, now);
  const previous = stringList(personalization.previous_result_ids);
  const clicked = stringList(personalization.clicked_ids);
  const history = stringList(personalization.history_ids);
  const explicitWeights = (personalization.global_weights ?? {}) as Record<string, number>;
  const userAdditions = String(b.user_additions ?? "").trim();

  yield ["start", { streaming: true, query }];

  // Global preprocess (Luna, deterministic fallback named) then user additions.
  let intent = deterministicPreprocess(query);
  let preprocess: Record<string, unknown> = { provider: "deterministic", fallback: false };
  if (b.preprocess !== false) {
    try {
      const labels = Array.isArray(b.labels) ? b.labels.map(String) : [];
      const r = await pool(
        env,
        "decision",
        estTokens(query),
        b,
        [{ provider: "openai", model: LUNA_MODEL, run: () => searchPreprocess(env, query, labels) }],
        { keyParams: { search: "venues-preprocess", query, labels }, cacheable: isCacheable(b) },
        scopes,
      );
      intent = r.value;
      preprocess = { provider: r.provider, model: r.model, effort: LUNA_EFFORT, fallback: false, routing: r.tried };
    } catch (e) {
      preprocess = {
        provider: "deterministic-fallback",
        model: "rules",
        fallback: true,
        routing: [`openai:failed(${(e as Error).message.slice(0, 120)})`, "deterministic:ok"],
      };
    }
  }
  const globalQuery = intent.terms.join(" ").trim() || query;
  const effective = [globalQuery, userAdditions].filter(Boolean).join(" "); // global stage sees both
  yield ["preprocess", { intent, preprocess, effective_query: effective, user_additions: userAdditions }];

  const byVenue: Partial<Record<SearchVenue, VenueHit[]>> = {};
  const venueStatus: Record<string, unknown> = {};
  // Client-supplied hits: binary-local / peer graphs, Launchpad local index.
  const supplied = (b.venue_hits ?? {}) as Record<string, unknown>;
  for (const [name, raw] of Object.entries(supplied)) {
    const venue = normalizeVenue(name);
    if (!venue || !Array.isArray(raw)) continue;
    const hits: VenueHit[] = raw.slice(0, limit).map((x: any, i: number) => ({
      id: String(x.id ?? `${venue}-${i}`),
      title: String(x.title ?? ""),
      text: String(x.text ?? x.summary ?? "").slice(0, 2000),
      venue,
      rank: typeof x.rank === "number" ? x.rank : i + 1,
      score: typeof x.score === "number" ? x.score : null,
      url: x.url ?? null,
    }));
    byVenue[venue] = hits;
    venueStatus[venue] = { status: "client_supplied", hits: hits.length };
    yield ["venue", { venue, status: venueStatus[venue], hits: hits.length, results: hits }];
  }
  // Venue fan-out concurrently; emit each event as that venue completes.
  const toFetch = requested.filter((v) => !venueStatus[v]);
  const lives: { done: boolean; promise: Promise<{ live: any; outcome: VenueOutcome }> }[] = [];
  for (const venue of toFetch) {
    const live: { done: boolean; promise: Promise<{ live: any; outcome: VenueOutcome }> } = {
      done: false,
      promise: Promise.resolve({ live: undefined, outcome: undefined as any }),
    };
    live.promise = searchOneVenue(env, venue, globalQuery, limit).then((outcome) => ({ live, outcome }));
    lives.push(live);
  }
  while (lives.some((l) => !l.done)) {
    const { live, outcome } = await Promise.race(lives.filter((l) => !l.done).map((l) => l.promise));
    live.done = true;
    byVenue[outcome.venue] = outcome.hits;
    venueStatus[outcome.venue] = outcome.status;
    yield ["venue", { venue: outcome.venue, status: outcome.status, hits: outcome.hits.length, results: outcome.hits }];
  }

  // --- global stage: fused + public-usage weights, optional Luna rerank ------
  const weights = await readGlobalUsageWeights(env, inline, explicitWeights, now);
  let results = aggregateVenues(byVenue, effective || query, limit);
  let rerank: Record<string, unknown> = { applied: false };
  let globalCacheState: "hit" | "miss" | "bypass" = "bypass";
  let personalCacheState: "hit" | "miss" | "bypass" = "bypass";
  const cacheEligible = isCacheable(b) && Object.keys(supplied).length === 0;
  const keys = cacheEligible
    ? await venueCacheKeys({
        query: effective || query,
        venues: requested,
        limit,
        weights,
        userId,
        previous,
        clicked,
        history,
      })
    : null;
  if (cacheEligible && env.METER) {
    const cached = await cacheRead<AggregatedHit[]>(env, keys!.globalKey);
    if (cached) {
      results = cached;
      globalCacheState = "hit";
      rerank = { applied: false, cached: true };
    } else {
      results = applyGlobalUsage(results, weights);
      if (b.rerank === true)
        ({ results, rerank } = await rerankStage(env, b, effective || query, results, scopes, "venues-rerank"));
      await cacheWrite(env, keys!.globalKey, results);
      globalCacheState = "miss";
    }
  } else {
    results = applyGlobalUsage(results, weights);
    if (b.rerank === true)
      ({ results, rerank } = await rerankStage(env, b, effective || query, results, scopes, "venues-rerank"));
  }
  yield ["global", { results, global_usage: { weights, scale: GLOBAL_BOOST_SCALE }, rerank, cache: globalCacheState }];

  // --- personal stage: distinct layer on top, cached per user ----------------
  const signals = await personalSignals(env, userId, inline, previous, clicked, history, now);
  let personal = results;
  let personalRerank: Record<string, unknown> = { applied: false };
  if (cacheEligible && env.METER) {
    const cached = await cacheRead<AggregatedHit[]>(env, keys!.personalKey);
    if (cached) {
      personal = cached;
      personalCacheState = "hit";
    } else {
      personal = applyPersonalBoosts(results, signals);
      if (b.personal_rerank === true)
        ({ results: personal, rerank: personalRerank } = await rerankStage(
          env,
          b,
          effective || query,
          personal,
          scopes,
          "venues-personal-rerank",
        ));
      await cacheWrite(env, keys!.personalKey, personal);
      personalCacheState = "miss";
    }
  } else {
    personal = applyPersonalBoosts(results, signals);
    if (b.personal_rerank === true)
      ({ results: personal, rerank: personalRerank } = await rerankStage(
        env,
        b,
        effective || query,
        personal,
        scopes,
        "venues-personal-rerank",
      ));
  }
  yield [
    "personal",
    {
      results: personal,
      personalization: { user_id: userId, user_additions: userAdditions, personal_rerank: personalRerank },
      cache: personalCacheState,
    },
  ];

  // Heavy follow-up auto-queues held for Colab, manual release only.
  let queued: Record<string, unknown> | null = null;
  if (b.queue_heavy === true) {
    if (BLOCKED_TIERS.has(sensitivityOf(b)) || containsSecretKey(b)) {
      queued = { status: "refused", note: "colab batch refuses secret/local-only/sensitive items" };
    } else {
      const job: BatchJob = {
        id: uid(),
        state: "held",
        created_at: new Date().toISOString(),
        target: "colab",
        items: [
          { id: "venues-followup", kind: "decision", payload: { query, intent, classification, venues: requested } },
        ],
      };
      await saveBatch(env, job);
      queued = { status: "held", batch_id: job.id, manual_release_required: true };
    }
  }
  const out: Record<string, unknown> = {
    query,
    intent,
    classification,
    requestor,
    venues: venueStatus,
    results: personal,
    preprocess,
    rerank,
    queued,
    effective_query: effective,
    user_id: userId,
    personalization: {
      user_id: userId,
      user_additions: userAdditions,
      personal_rerank: personalRerank,
      global_usage_weights: weights,
    },
    cache: { global: globalCacheState, personal: personalCacheState },
  };
  queueSearchTrace(env, ctx, {
    kind: "venues-aggregate",
    sensitivity: sensitivityOf(b) || "internal",
    model: String(preprocess.model ?? "rules"),
    effort: preprocess.fallback ? null : LUNA_EFFORT,
    input: { query, venues: requested, classification, requestor_primary: requestor.primary },
    output: { intent, venues: venueStatus, result_ids: personal.map((h) => h.id) },
  });
  yield ["final", out];
}

// --- GET /api/doc: Launchpad doc viewer backend (#37583, #37553) -----------
// Public data only (Atlas public filter): unauthenticated GitHub API, so
// private/missing repos are a plain 404. GITHUB_TOKEN, when set, only
// raises the rate limit — visibility is checked first and a private repo
// still 404s. No bearer auth: the Launchpad web fetch sends none, and
// everything served is already public. Contract (launchpad/web/app.js
// maybeDocView): ?repo=<owner/name>&ref=<sha-or-ref>&path=<path> → JSON;
// d.entries present = dir view, else {text, license, source} file view.
// License expr tree mirrors id_search.licenses / docview.js:
// ["lic",id] | ["and",[...]] | ["or",[...]].

export type LicenseExpr = ["lic", string] | ["and", LicenseExpr[]] | ["or", LicenseExpr[]];

const DOC_MAX_BYTES = 1_000_000;
const DOC_LANG: Record<string, string> = {
  ".py": "python", ".rs": "rust", ".ts": "typescript", ".tsx": "typescript",
  ".js": "javascript", ".mjs": "javascript", ".md": "markdown",
  ".markdown": "markdown", ".toml": "toml", ".nix": "nix", ".go": "go",
  ".roc": "roc", ".json": "json", ".sh": "bash", ".html": "html",
  ".css": "css", ".yml": "yaml", ".yaml": "yaml", ".txt": "text",
};
export const docLanguage = (p: string): string =>
  DOC_LANG[p.slice(p.lastIndexOf(".")).toLowerCase()] ?? "text";

const LICENSE_HINTS: [RegExp, string][] = [
  [/BlueOak-1\.0\.0|Blue Oak Model License/i, "BlueOak-1.0.0"],
  [/Apache License,? Version 2\.0|Apache-2\.0/i, "Apache-2.0"],
  [/MIT License|SPDX-License-Identifier:\s*MIT\b/i, "MIT"],
  [/CC[- ]BY[- ]SA[- ]4\.0|Creative Commons Attribution-ShareAlike/i, "CC-BY-SA-4.0"],
  [/CC[- ]BY[- ]4\.0|Creative Commons Attribution 4\.0/i, "CC-BY-4.0"],
  [/GNU GENERAL PUBLIC LICENSE[\s\S]{0,200}Version 3/i, "GPL-3.0-only"],
  [/GNU GENERAL PUBLIC LICENSE[\s\S]{0,200}Version 2/i, "GPL-2.0-only"],
  [/Mozilla Public License Version 2\.0|MPL-2\.0/i, "MPL-2.0"],
  [/Boost Software License/i, "BSL-1.0"],
  [/The Unlicense/i, "Unlicense"],
  [/ISC License/i, "ISC"],
  [/BSD 3-Clause/i, "BSD-3-Clause"],
  [/BSD 2-Clause/i, "BSD-2-Clause"],
];
/** SPDX-ish ids named in a license file's name or head. Filename wins
 * first (LICENSE-MIT), then content hints, then an SPDX identifier. */
export function detectLicenseIds(name: string, text = ""): string[] {
  const found: string[] = [];
  const add = (id: string) => {
    if (!found.includes(id)) found.push(id);
  };
  const upper = name.toUpperCase();
  if (/BLUEOAK|BLUE-OAK/.test(upper)) add("BlueOak-1.0.0");
  if (/APACHE/.test(upper)) add("Apache-2.0");
  if (/(^|[-_.])MIT($|[-_.])/.test(upper)) add("MIT");
  if (/CC-BY-SA/.test(upper)) add("CC-BY-SA-4.0");
  if (/GPL-?3/.test(upper)) add("GPL-3.0-only");
  if (/GPL-?2/.test(upper)) add("GPL-2.0-only");
  if (/MPL/.test(upper)) add("MPL-2.0");
  for (const [pat, id] of LICENSE_HINTS) if (pat.test(text)) add(id);
  const spdx = text.match(/SPDX-License-Identifier:\s*([A-Za-z0-9.+-]+)/);
  if (spdx) add(spdx[1]);
  return found;
}
const licenseExpr = (ids: string[]): LicenseExpr | null =>
  !ids.length ? null : ids.length === 1 ? ["lic", ids[0]] : ["and", ids.map((id) => ["lic", id] as LicenseExpr)];

interface GhEntry {
  name: string;
  path: string;
  type: string;
  size?: number;
  content?: string;
  encoding?: string;
  download_url?: string | null;
  html_url?: string;
}

async function ghFetch(env: Env, url: string): Promise<Response> {
  const headers: Record<string, string> = {
    accept: "application/vnd.github+json",
    "user-agent": "ai-router-docview",
    "x-github-api-version": "2022-11-28",
  };
  if (env.GITHUB_TOKEN) headers.authorization = `Bearer ${env.GITHUB_TOKEN}`;
  // cf cache: GitHub answers are shared across viewers; this is what
  // keeps the unauthenticated 60/hr/IP budget alive in prod.
  return fetch(url, { headers, cf: { cacheTtl: 3600, cacheEverything: true } } as RequestInit);
}
const ghJson = async (env: Env, url: string): Promise<{ status: number; data: any }> => {
  const r = await ghFetch(env, url);
  return { status: r.status, data: r.ok ? await r.json().catch(() => null) : null };
};

/** Best-effort license: LICENSE* files at repo root + each ancestor dir
 * of path, AND of every distinct id found. Failures contribute nothing. */
async function docLicense(
  env: Env,
  repo: string,
  sha: string,
  path: string,
  knownDir?: { dir: string; entries: GhEntry[] },
): Promise<LicenseExpr | null> {
  const dirs = [""];
  const parts = path.split("/").filter(Boolean);
  for (let i = 1; i < parts.length; i++) dirs.push(parts.slice(0, i).join("/"));
  const ids: string[] = [];
  await Promise.all(
    dirs.map(async (dir) => {
      let entries: GhEntry[] | null =
        knownDir && knownDir.dir === dir ? knownDir.entries : null;
      if (!entries) {
        const url =
          `https://api.github.com/repos/${repo}/contents${dir ? "/" + dir.split("/").map(encodeURIComponent).join("/") : ""}` +
          `?ref=${encodeURIComponent(sha)}`;
        const { status, data } = await ghJson(env, url).catch(() => ({ status: 0, data: null }));
        if (status !== 200 || !Array.isArray(data)) return;
        entries = data as GhEntry[];
      }
      const licFiles = entries.filter(
        (e) => e.type === "file" && /^(LICENSE|LICENCE|COPYING|NOTICE)/i.test(e.name),
      );
      await Promise.all(
        licFiles.map(async (e) => {
          let text = "";
          if (e.download_url) {
            try {
              const r = await ghFetch(env, e.download_url);
              if (r.ok) text = (await r.text()).slice(0, 8000);
            } catch {
              /* filename detection still applies */
            }
          }
          for (const id of detectLicenseIds(e.name, text)) if (!ids.includes(id)) ids.push(id);
        }),
      );
    }),
  );
  return licenseExpr(ids.sort());
}

const BINARY_EXT =
  /\.(png|jpe?g|gif|webp|ico|pdf|zip|gz|xz|zst|tar|wasm|so|dll|exe|bin|woff2?|ttf|otf|mp3|mp4|mov|parquet|db|sqlite)$/i;

async function docRoute(req: Request, env: Env, ctx?: ExecutionContext): Promise<Response> {
  const url = new URL(req.url);
  const repo = url.searchParams.get("repo") ?? "";
  const ref = url.searchParams.get("ref") || "main";
  const rawPath = (url.searchParams.get("path") ?? "").replace(/^\/+/, "");
  const path = rawPath === "." ? "" : rawPath.replace(/\/+$/, "");
  const bad = (m: string) => err(400, m);
  if (!/^[A-Za-z0-9][A-Za-z0-9-]*\/[A-Za-z0-9._-]+$/.test(repo) || repo.includes(".."))
    return bad("repo must be <owner>/<name>");
  if (!/^[A-Za-z0-9][A-Za-z0-9._/-]*$/.test(ref) || ref.includes("..") || ref.endsWith("/"))
    return bad("ref is not a valid git ref");
  if (
    path.includes("\\") ||
    path.includes("\0") ||
    path.split("/").some((s) => s === ".." || s === ".")
  )
    return bad("path must not contain traversal segments");

  // Edge cache: sha-pinned answers are immutable; main moves, keep short.
  const pinned = /^[0-9a-f]{7,40}$/i.test(ref);
  const cacheKey = new Request(url.toString());
  const cache = typeof caches !== "undefined" ? caches.default : null;
  if (cache) {
    const hit = await cache.match(cacheKey).catch(() => undefined);
    if (hit) return hit;
  }
  const done = (data: unknown, status = 200): Response => {
    const r = json(data, status);
    r.headers.set("access-control-allow-origin", "*");
    r.headers.set(
      "cache-control",
      status === 200
        ? `public, max-age=60, s-maxage=${pinned ? 86400 : 300}`
        : "public, max-age=0, s-maxage=60",
    );
    if (cache && status === 200) {
      const put = cache.put(cacheKey, r.clone()).catch(() => undefined);
      if (ctx) ctx.waitUntil(put);
      else void put;
    }
    return r;
  };
  const fail = (status: number, message: string) => done({ error: { message } }, status);

  // A token must never widen what is servable: private stays 404.
  if (env.GITHUB_TOKEN) {
    const { status, data } = await ghJson(env, `https://api.github.com/repos/${repo}`);
    if (status === 404 || data?.private) return fail(404, `repo ${repo} not found (public repos only)`);
    if (status !== 200) return fail(502, `github repo lookup failed (${status})`);
  }

  // Resolve ref → sha (sha-like refs are already pinned, no lookup).
  let sha = ref;
  if (!pinned) {
    const { status, data } = await ghJson(
      env,
      `https://api.github.com/repos/${repo}/commits/${encodeURIComponent(ref)}`,
    );
    if (status === 404) return fail(404, `repo ${repo} or ref ${ref} not found (public repos only)`);
    if (status === 403 || status === 429)
      return fail(429, "github rate limit reached; retry shortly (responses are cached)");
    if (status !== 200 || !data?.sha) return fail(502, `github ref lookup failed (${status})`);
    sha = String(data.sha);
  }

  const contentsUrl =
    `https://api.github.com/repos/${repo}/contents${path ? "/" + path.split("/").map(encodeURIComponent).join("/") : ""}` +
    `?ref=${encodeURIComponent(sha)}`;
  const { status, data } = await ghJson(env, contentsUrl);
  if (status === 404) return fail(404, `${path || "/"} not found in ${repo}@${ref}`);
  if (status === 403 || status === 429)
    return fail(429, "github rate limit reached; retry shortly (responses are cached)");
  if (status !== 200 || !data) return fail(502, `github contents lookup failed (${status})`);

  const base = {
    repo,
    ref,
    sha,
    path,
    permalink: `/doc/${repo}/main/${sha}/${path}`,
    dynamic_main: `/doc/${repo}/main/${path}`,
  };

  if (Array.isArray(data)) {
    const entries = (data as GhEntry[]).map((e) => e.path).sort();
    const readme = entries.find((e) => /(^|\/)README/i.test(e)) ?? null;
    const license = await docLicense(env, repo, sha, path ? `${path}/x` : "x", {
      dir: path,
      entries: data as GhEntry[],
    });
    return done({
      ...base,
      entries,
      readme,
      license,
      source: `https://github.com/${repo}/tree/${sha}/${path}`,
    });
  }

  const file = data as GhEntry;
  if (file.type !== "file") return fail(404, `${path} is not a file in ${repo}@${ref}`);
  if ((file.size ?? 0) > DOC_MAX_BYTES)
    return fail(413, `${path} is ${file.size} bytes; doc viewer cap is ${DOC_MAX_BYTES}`);
  if (BINARY_EXT.test(path)) return fail(415, `${path} is binary; doc viewer serves text only`);
  let text: string;
  if (file.encoding === "base64" && typeof file.content === "string") {
    try {
      const bin = atob(file.content.replace(/\s/g, ""));
      const bytes = Uint8Array.from(bin, (c) => c.charCodeAt(0));
      if (bytes.includes(0)) return fail(415, `${path} is binary; doc viewer serves text only`);
      text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    } catch {
      return fail(415, `${path} is not valid UTF-8 text`);
    }
  } else if (file.download_url) {
    const r = await ghFetch(env, file.download_url);
    if (!r.ok) return fail(502, `github raw fetch failed (${r.status})`);
    text = await r.text();
    if (text.includes("\0")) return fail(415, `${path} is binary; doc viewer serves text only`);
  } else {
    return fail(502, `github returned no content for ${path}`);
  }
  const license = await docLicense(env, repo, sha, path);
  return done({
    ...base,
    text,
    license,
    language: docLanguage(path),
    size: file.size ?? text.length,
    source: `https://github.com/${repo}/blob/${sha}/${path}`,
  });
}

const worker = {
  async fetch(req: Request, env: Env, ctx?: ExecutionContext): Promise<Response> {
    const url = new URL(req.url);
    const path = url.pathname.replace(/\/$/, "") || "/";
    if (path === "/health" || path === "/version") {
      return json({
        ok: true,
        service: "ai-router",
        version: env.VERSION ?? "unknown",
        gemini: env.GEMINI_ENABLED === "1" ? "enabled" : "disabled",
        gcp_gpu:
          env.GCP_GPU_ENDPOINT && env.GCP_GPU_TOKEN
            ? "configured"
            : "not configured (no free GPU tier; provisioning blocked #37223)",
      });
    }
    try {
      if (path === "/api/doc" && req.method === "GET") return docRoute(req, env, ctx);
      if (path === "/rerank" && req.method === "POST") {
        const scopes = await authCaps(env, req);
        if (!hasCap(scopes, "ai:rerank")) return err(403, "this token does not hold the ai:rerank capability");
        const b = await bodyJson(req);
        const query = String(b.query ?? "");
        const docs = Array.isArray(b.documents) ? b.documents.map(String) : [];
        if (!query || !docs.length) return err(400, "rerank needs a query and at least one document");
        if (docs.length > 200) return err(400, "rerank takes at most 200 documents");
        const tokens = estTokens(query + docs.join(" "));
        const { value, provider, model, tried, cost, query_id, cache_hit, cacheable } = await pool(
          env,
          "rerank",
          tokens,
          b,
          [
            {
              provider: "workers-ai",
              model: "@cf/baai/bge-reranker-base",
              run: () => rerankWorkersAi(env, query, docs),
            },
            { provider: "cohere", model: "rerank-v3.5", run: () => rerankCohere(env, query, docs) },
            { provider: "voyage", model: "rerank-3-lite", run: () => rerankVoyage(env, query, docs) },
            { provider: "gcp-gpu", model: "gpu-rerank", run: () => rerankGcpGpu(env, query, docs) },
          ],
          { keyParams: { query, documents: docs }, cacheable: isCacheable(b) },
          scopes,
        );
        const topK = typeof b.top_k === "number" ? Math.max(1, Math.min(docs.length, b.top_k)) : docs.length;
        return json({
          results: value.slice(0, topK).map((r) => ({ index: r.index, score: r.score, document: docs[r.index] })),
          provider,
          model,
          routing: tried,
          estimated_cost_usd: cost,
          query_id,
          cache: { cacheable, hit: cache_hit },
        });
      }

      if (path === "/embed" && req.method === "POST") {
        const scopes = await authCaps(env, req);
        if (!hasCap(scopes, "ai:embed")) return err(403, "this token does not hold the ai:embed capability");
        const b = await bodyJson(req);
        const texts = Array.isArray(b.texts) ? b.texts.map(String) : b.text ? [String(b.text)] : [];
        if (!texts.length) return err(400, "embed needs text or texts");
        if (texts.length > 100) return err(400, "embed takes at most 100 texts");
        const space = String(b.space ?? "atlas");
        const tokens = estTokens(texts.join(" "));
        const spaces: Record<string, Attempt<number[][]>> = {
          atlas: { provider: "atlas-service", model: ATLAS_MODEL, run: () => embedAtlas(env, texts) },
          "bge-m3": { provider: "workers-ai", model: "@cf/baai/bge-m3", run: () => embedWorkersAi(env, texts) },
          cohere: { provider: "cohere", model: "embed-v4.0", run: () => embedCohere(env, texts) },
          openai: { provider: "openai", model: "text-embedding-3-small", run: () => embedOpenAi(env, texts) },
          voyage: { provider: "voyage", model: "voyage-4-lite", run: () => embedVoyage(env, texts) },
        };
        const attempt = spaces[space];
        if (!attempt)
          return err(
            400,
            `unknown embed space "${space}": use "atlas" (default, matches stored Atlas vectors), "bge-m3", "cohere", "openai", or "voyage" for shadow/migration only`,
          );
        const attempts =
          space === "atlas"
            ? [attempt, { provider: "gcp-gpu" as Provider, model: ATLAS_MODEL, run: () => embedGcpGpu(env, texts) }]
            : [attempt];
        const { value, provider, model, tried, cost, query_id, cache_hit, cacheable } = await pool(
          env,
          "embed",
          tokens,
          b,
          attempts,
          {
            keyParams: { texts, space, pinned: space === "atlas" ? `${ATLAS_MODEL}/${ATLAS_DIMS}` : space },
            cacheable: isCacheable(b),
          },
          scopes,
        );
        // Store all embeds in Atlas + auto-categorize, never blocking.
        const storing = storeEmbeds(env, texts, value, space, model, sensitivityOf(b)).catch(async (e) => {
          await emitEvent(env, "embed.store_failed", `Atlas embed store failed: ${(e as Error).message}`, { space });
        });
        if (ctx) ctx.waitUntil(storing);
        else void storing;
        return json({
          space,
          model,
          dims: value[0]?.length ?? 0,
          vectors: value,
          provider,
          routing: tried,
          estimated_cost_usd: cost,
          query_id,
          cache: { cacheable, hit: cache_hit },
          atlas_store: "queued",
          warning:
            space === "atlas"
              ? undefined
              : "this space does not match stored Atlas vectors; use for shadow A/B or migration re-embed only",
        });
      }

      if (path === "/decision" && req.method === "POST") {
        const scopes = await authCaps(env, req);
        if (!hasCap(scopes, "ai:decision")) return err(403, "this token does not hold the ai:decision capability");
        const b = (await bodyJson(req)) as unknown as DecisionBody;
        if (b.state === undefined || !b.questions || !Object.keys(b.questions).length) {
          return err(400, "decision needs a state and at least one typed question");
        }
        const tokens = estTokens(JSON.stringify(b.state) + JSON.stringify(b.questions));
        const clefFirst = b.quality === "precision" ? "clef" : "clef-flash";
        const clefSecond = clefFirst === "clef" ? "clef-flash" : "clef";
        const { value, provider, model, tried, cost, query_id, cache_hit, cacheable } = await pool(
          env,
          "decision",
          tokens,
          b,
          [
            {
              provider: "workers-ai",
              model: clefFirst,
              run: () => decisionClef(env, b, clefFirst as "clef" | "clef-flash"),
            },
            { provider: "opencode", model: "big-pickle", run: () => decisionOpencode(env, b) },
            {
              provider: "groq",
              model: "llama-3.3-70b-versatile",
              run: () =>
                decisionChat(
                  "https://api.groq.com/openai/v1/chat/completions",
                  bearer(env.GROQ_API_KEY),
                  "llama-3.3-70b-versatile",
                  b,
                  "groq decision",
                ),
            },
            { provider: "jev", model: "jev-latest", run: () => decisionJev(env, b) },
            {
              provider: "workers-ai",
              model: clefSecond,
              run: () => decisionClef(env, b, clefSecond as "clef" | "clef-flash"),
            },
            {
              provider: "mistral",
              model: "mistral-small-latest",
              run: () =>
                decisionChat(
                  "https://api.mistral.ai/v1/chat/completions",
                  bearer(env.MISTRAL_API_KEY),
                  "mistral-small-latest",
                  b,
                  "mistral decision",
                ),
            },
            {
              provider: "openai",
              model: "gpt-5-nano",
              run: () =>
                decisionChat(
                  "https://api.openai.com/v1/chat/completions",
                  bearer(env.OPENAI_API_KEY),
                  "gpt-5-nano",
                  b,
                  "openai decision",
                ),
            },
            { provider: "anthropic", model: "claude-haiku-4-5", run: () => decisionAnthropic(env, b) },
            { provider: "gcp-gpu", model: "gpu-llm", run: () => decisionGcpGpu(env, b) },
            { provider: "gemini", model: "gemini-2.5-flash-lite", run: () => decisionGemini(env, b) },
          ],
          {
            keyParams: { state: b.state, questions: b.questions, quality: b.quality ?? "fast" },
            cacheable: isCacheable(b as unknown as Record<string, unknown>),
          },
          scopes,
        );
        return json({
          answers: value,
          provider,
          model,
          routing: tried,
          estimated_cost_usd: cost,
          query_id,
          cache: { cacheable, hit: cache_hit },
        });
      }

      if (path === "/search/preprocess" && req.method === "POST") {
        const scopes = await authCaps(env, req);
        if (!hasCap(scopes, "ai:decision")) return err(403, "this token does not hold the ai:decision capability");
        const b = await bodyJson(req);
        const text = String(b.text ?? b.query ?? "");
        if (!text) return err(400, "search preprocess needs text");
        const labels = Array.isArray(b.labels) ? b.labels.map(String) : [];
        try {
          const { value, provider, model, tried, cost, query_id } = await pool(
            env,
            "decision",
            estTokens(text),
            b,
            [{ provider: "openai", model: LUNA_MODEL, run: () => searchPreprocess(env, text, labels) }],
            { keyParams: { search: "preprocess", text, labels }, cacheable: isCacheable(b) },
            scopes,
          );
          const out = {
            ...value,
            label_boosts: value.labels.map((label) => ({ label, factor: 2.0 })),
            provider,
            model,
            effort: LUNA_EFFORT,
            fallback: false,
            routing: tried,
            estimated_cost_usd: cost,
            query_id,
          };
          queueSearchTrace(env, ctx, {
            kind: "preprocess-luna",
            sensitivity: sensitivityOf(b) || "internal",
            model,
            effort: LUNA_EFFORT,
            cache: isCacheable(b) ? "MISS" : "BYPASS",
            input: { text, labels },
            output: { terms: value.terms, kind: value.kind, labels: value.labels },
          });
          return json(out);
        } catch (e) {
          const intent = deterministicPreprocess(text);
          const out = {
            ...intent,
            label_boosts: intent.labels.map((label) => ({ label, factor: 2.0 })),
            provider: "deterministic-fallback",
            model: "rules",
            effort: LUNA_EFFORT,
            fallback: true,
            routing: [`openai:failed(${(e as Error).message.slice(0, 120)})`, "deterministic:ok"],
            estimated_cost_usd: 0,
          };
          queueSearchTrace(env, ctx, {
            kind: "preprocess-deterministic",
            sensitivity: sensitivityOf(b) || "internal",
            model: "rules",
            effort: null,
            input: { text, labels },
            output: { terms: intent.terms, kind: intent.kind, labels: intent.labels },
          });
          return json(out);
        }
      }

      if (path === "/search/rerank" && req.method === "POST") {
        const scopes = await authCaps(env, req);
        if (!hasCap(scopes, "ai:rerank")) return err(403, "this token does not hold the ai:rerank capability");
        const b = await bodyJson(req);
        const query = String(b.query ?? "");
        const rawDocs = Array.isArray(b.documents) ? b.documents : [];
        const docs = rawDocs.map((d: any, i: number) =>
          typeof d === "string"
            ? { id: String(i), summary: d }
            : { id: String(d.id ?? i), summary: String(d.summary ?? d.text ?? d.document ?? "") },
        );
        if (!query || !docs.length) return err(400, "search rerank needs a query and at least one document");
        if (docs.length > 200) return err(400, "search rerank takes at most 200 documents");
        const topN = typeof b.top_n === "number" ? Math.max(1, Math.min(docs.length, b.top_n)) : 20;
        const head = docs.slice(0, topN);
        const tail = docs.slice(topN);
        try {
          const { value, provider, model, tried, cost, query_id } = await pool(
            env,
            "rerank",
            estTokens(query + head.map((d) => d.summary).join(" ")),
            b,
            [{ provider: "openai", model: LUNA_MODEL, run: () => searchRerank(env, query, head) }],
            { keyParams: { search: "rerank", query, documents: head }, cacheable: isCacheable(b) },
            scopes,
          );
          const order = [...value, ...tail.map((d) => d.id)];
          const out = {
            order,
            results: order.map((id, index) => ({ id, index })),
            provider,
            model,
            effort: LUNA_EFFORT,
            fallback: false,
            routing: tried,
            estimated_cost_usd: cost,
            query_id,
          };
          queueSearchTrace(env, ctx, {
            kind: "rerank-luna",
            sensitivity: sensitivityOf(b) || "internal",
            model,
            effort: LUNA_EFFORT,
            cache: isCacheable(b) ? "MISS" : "BYPASS",
            input: { query, documents: head },
            output: { order },
          });
          return json(out);
        } catch (e) {
          const order = docs.map((d) => d.id);
          const out = {
            order,
            results: order.map((id, index) => ({ id, index })),
            provider: "deterministic-fallback",
            model: "identity",
            effort: LUNA_EFFORT,
            fallback: true,
            routing: [`openai:failed(${(e as Error).message.slice(0, 120)})`, "identity:ok"],
            estimated_cost_usd: 0,
          };
          queueSearchTrace(env, ctx, {
            kind: "rerank-deterministic",
            sensitivity: sensitivityOf(b) || "internal",
            model: "identity",
            effort: null,
            input: { query, documents: head },
            output: { order },
          });
          return json(out);
        }
      }

      if ((path === "/search/venues" || path === "/search/venues/stream") && req.method === "POST") {
        const scopes = await authCaps(env, req);
        if (!hasCap(scopes, "ai:decision")) return err(403, "this token does not hold the ai:decision capability");
        const b = await bodyJson(req);
        const query = String(b.query ?? b.text ?? "");
        if (!query) return err(400, "search venues needs a query");
        const requested: SearchVenue[] = Array.isArray(b.venues)
          ? [...new Set(b.venues.map((v) => normalizeVenue(String(v))).filter(Boolean) as SearchVenue[])]
          : [...SEARCH_VENUES];
        if (!requested.length) return err(400, `venues must be among ${SEARCH_VENUES.join(", ")}`);
        const events = runVenueSearch(env, req, ctx, b, scopes);
        const acceptSse = (req.headers.get("accept") ?? "").includes("text/event-stream");
        // Streaming is the default client path; explicit stream:false keeps JSON.
        if (path.endsWith("/stream") || b.stream === true || (acceptSse && b.stream !== false))
          return sseResponse(events);
        let final: Record<string, unknown> | null = null;
        for await (const [event, data] of events) if (event === "final") final = data;
        return json(final ?? { error: "search stream produced no final payload" });
      }

      // Activity: public by default (feeds global weights); private is owner-only.
      if (path === "/search/activity" && req.method === "POST") {
        const scopes = await authCaps(env, req);
        if (!hasCap(scopes, "ai:decision")) return err(403, "this token does not hold the ai:decision capability");
        const b = await bodyJson(req);
        const userId = String(b.user_id ?? "anonymous");
        const itemId = String(b.item_id ?? "");
        const kind = String(b.kind ?? "");
        const visibility = b.visibility === "private" ? "private" : "public";
        if (!itemId || ACTIVITY_KIND_WEIGHTS[kind] === undefined)
          return err(400, `activity needs item_id and kind among ${ACTIVITY_KINDS.join(", ")}`);
        if (!env.METER) return err(503, "activity recording needs the METER KV binding");
        const now = Date.now();
        const contribution = activityContribution(kind, Number(b.value ?? 1));
        if (visibility === "public")
          await recordActivityAggregate(env, globalActivityKey(itemId), itemId, contribution, now, GLOBAL_HALF_LIFE_S);
        await recordActivityAggregate(
          env,
          personalActivityKey(userId, itemId),
          itemId,
          contribution,
          now,
          PERSONAL_HALF_LIFE_S,
        );
        return json({
          ok: true,
          user_id: userId,
          item_id: itemId,
          kind,
          visibility,
          stored: { global: visibility === "public", personal: true },
        });
      }

      // Leaderboard: top public items from the global aggregates, bounded.
      if (path === "/search/leaderboard" && req.method === "GET") {
        const scopes = await authCaps(env, req);
        if (!hasCap(scopes, "ai:decision")) return err(403, "this token does not hold the ai:decision capability");
        const limit = Math.max(1, Math.min(100, Number(url.searchParams.get("limit") ?? 20) || 20));
        const raw = await readActivityAggregates(env, "activity:global:", GLOBAL_HALF_LIFE_S, Date.now());
        const items = Object.entries(raw)
          .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
          .slice(0, limit)
          .map(([id, weight]) => ({ id, weight }));
        return json({ items, count: items.length, source: env.METER ? "global-aggregates" : "no-meter-kv" });
      }

      if (path === "/batch/submit" && req.method === "POST") {
        if (!(await authorized(env, req, "ai:batch")))
          return err(403, "this token does not hold the ai:batch capability");
        const b = await bodyJson(req);
        const items = Array.isArray(b.items) ? (b.items as BatchJob["items"]) : [];
        if (!items.length || items.length > 500) return err(400, "batch submit needs 1..500 items {id, kind, payload}");
        const target = b.target === "colab" ? "colab" : "pool";
        if (target === "colab") {
          // Colab is an external Google runtime: blocked sensitivity
          // tiers and secret-named params never leave for it.
          for (const it of items) {
            const payload = (it.payload ?? {}) as Record<string, unknown>;
            if (BLOCKED_TIERS.has(sensitivityOf(payload)) || containsSecretKey(payload))
              return err(400, "colab batch refuses secret/local-only/sensitive items (external runtime)");
          }
        }
        const job: BatchJob = {
          id: uid(),
          state: target === "colab" ? "held" : "accumulating",
          created_at: new Date().toISOString(),
          items,
          target,
        };
        await saveBatch(env, job);
        if (target === "pool" && ctx) ctx.waitUntil(processBatch(env, job));
        return json(
          {
            job_id: job.id,
            state: job.state,
            target,
            items: items.length,
            ...(target === "colab"
              ? { manual_release_required: true, release: `POST /batch/${job.id}/release (ai:admin)` }
              : {}),
          },
          202,
        );
      }
      // External runner (Colab notebook) claim/complete. KV has no CAS,
      // so claim is lease + hashed token: a lost race surfaces as a
      // 409 on complete, and an expired lease makes the job claimable
      // again. Poll no faster than ~15s (one KV list per claim).
      if (path === "/batch/claim" && req.method === "POST") {
        if (!(await authorized(env, req, "ai:batch")))
          return err(403, "this token does not hold the ai:batch capability");
        if (!env.METER) return err(503, "batch queue needs the METER KV binding");
        const b = await bodyJson(req).catch(() => ({}) as Record<string, unknown>);
        const runner = String(b.runner_id ?? "colab").slice(0, 128);
        const kinds = Array.isArray(b.kinds) ? b.kinds.map(String) : null;
        const lease = Math.max(60, Math.min(3600, Number(b.lease_seconds ?? 900) || 900));
        const { keys } = await env.METER.list({ prefix: "batch:", limit: 1000 });
        const now = Date.now();
        const candidates: BatchJob[] = [];
        for (const k of keys) {
          const raw = await kvGet(env, k.name);
          if (!raw) continue;
          let job: BatchJob;
          try {
            job = JSON.parse(raw) as BatchJob;
          } catch {
            continue;
          }
          if (job.target !== "colab") continue;
          const claimable =
            job.state === "queued" || (job.state === "claimed" && Date.parse(job.lease_expires_at ?? "") < now);
          if (!claimable) continue;
          if (kinds && !job.items.every((i) => kinds.includes(i.kind))) continue;
          candidates.push(job);
        }
        candidates.sort((a, b2) => a.created_at.localeCompare(b2.created_at));
        const job = candidates[0];
        if (!job) return json({ job: null, poll_after_seconds: 15 });
        const claimToken = crypto.randomUUID() + crypto.randomUUID();
        job.state = "claimed";
        job.claimed_by = runner;
        job.claim_token_hash = await sha256hex(claimToken);
        job.lease_expires_at = new Date(now + lease * 1000).toISOString();
        await saveBatch(env, job);
        await emitEvent(
          env,
          "batch.claimed",
          `Colab runner ${runner} claimed batch ${job.id} (${job.items.length} items)`,
          { job_id: job.id, runner },
        );
        return json({
          job: { job_id: job.id, items: job.items, created_at: job.created_at },
          claim_token: claimToken,
          lease_expires_at: job.lease_expires_at,
        });
      }
      // Manual-trigger gate: releasing a held colab job is the only
      // way it becomes claimable. No cron/queue-depth auto-release.
      const releaseMatch = path.match(/^\/batch\/([\w-]+)\/release$/);
      if (releaseMatch && req.method === "POST") {
        if (!(await authorized(env, req, "ai:admin")))
          return err(403, "releasing a colab batch is a manual trigger and needs the ai:admin capability");
        const raw = await kvGet(env, `batch:${releaseMatch[1]}`);
        if (!raw) return err(404, "no such batch job (results expire after 7 days)");
        const job = JSON.parse(raw) as BatchJob;
        if (job.target !== "colab") return err(400, "only colab-target jobs are held for manual release");
        if (job.state !== "held") return err(409, `batch job is ${job.state}, not held`);
        const b = await bodyJson(req).catch(() => ({}) as Record<string, unknown>);
        job.state = "queued";
        job.released_by = String(b.released_by ?? "manual").slice(0, 128);
        job.released_at = new Date().toISOString();
        await saveBatch(env, job);
        await emitEvent(env, "batch.released", `Colab batch ${job.id} manually released (${job.items.length} items)`, {
          job_id: job.id,
          released_by: job.released_by,
        });
        return json({ job_id: job.id, state: job.state, released_by: job.released_by, released_at: job.released_at });
      }
      const completeMatch = path.match(/^\/batch\/([\w-]+)\/complete$/);
      if (completeMatch && req.method === "POST") {
        if (!(await authorized(env, req, "ai:batch")))
          return err(403, "this token does not hold the ai:batch capability");
        const raw = await kvGet(env, `batch:${completeMatch[1]}`);
        if (!raw) return err(404, "no such batch job (results expire after 7 days)");
        const job = JSON.parse(raw) as BatchJob;
        const b = await bodyJson(req);
        if (job.state === "done") return json({ job_id: job.id, state: "done", already: true });
        if (job.state !== "claimed") return err(409, `batch job is ${job.state}, not claimed`);
        const given = String(b.claim_token ?? "");
        if (!given || (await sha256hex(given)) !== job.claim_token_hash)
          return err(409, "claim token does not match the current lease (job may have been reclaimed)");
        const results = (b.results ?? {}) as Record<string, unknown>;
        if (typeof results !== "object" || Array.isArray(results))
          return err(400, "complete needs results: {<item_id>: <result>}");
        const ids = new Set(job.items.map((i) => i.id));
        for (const id of Object.keys(results)) if (!ids.has(id)) return err(400, `result for unknown item id "${id}"`);
        const missing = [...ids].filter((id) => !(id in results));
        if (missing.length && b.partial !== true)
          return err(400, `missing results for ${missing.length} items (pass partial:true to accept)`);
        job.state = "done";
        job.results = results;
        job.completed_by = job.claimed_by;
        job.completed_at = new Date().toISOString();
        delete job.claim_token_hash;
        await saveBatch(env, job);
        await emitEvent(env, "batch.completed", `Colab runner ${job.completed_by} completed batch ${job.id}`, {
          job_id: job.id,
          items: job.items.length,
        });
        return json({ job_id: job.id, state: "done", items: job.items.length, results: Object.keys(results).length });
      }
      const batchMatch = path.match(/^\/batch\/([\w-]+)(\/retrieve)?$/);
      if (batchMatch && (req.method === "GET" || req.method === "POST")) {
        if (!(await authorized(env, req, "ai:batch")))
          return err(403, "this token does not hold the ai:batch capability");
        const raw = await kvGet(env, `batch:${batchMatch[1]}`);
        if (!raw) return err(404, "no such batch job (results expire after 7 days)");
        let job = JSON.parse(raw) as BatchJob;
        if (job.state === "accumulating") job = await processBatch(env, job);
        return json(batchView(job));
      }

      if (path === "/atlas/node-summaries" && req.method === "POST") {
        if (!(await authorized(env, req, "ai:batch")))
          return err(403, "this token does not hold the ai:batch capability");
        const b = await bodyJson(req);
        const nodes = Array.isArray(b.nodes) ? (b.nodes as Record<string, unknown>[]) : [];
        if (!nodes.length || nodes.length > 500)
          return err(
            400,
            "node-summaries needs 1..500 nodes {node_id, node_kind, path, sensitivity, summary, classifications, content_hash, embedding?}",
          );
        const res = await storeNodeSummaries(env, nodes);
        await emitEvent(
          env,
          "atlas.node_summaries",
          `Ingested ${nodes.length} Atlas node summaries (${res.stored} stored, ${res.queued} queued)`,
          { nodes: nodes.length, ...res },
        );
        return json({ ok: true, nodes: nodes.length, ...res }, 202);
      }
      if (path === "/cache/clear" && req.method === "POST") {
        if (!(await authorized(env, req, "ai:admin")))
          return err(403, "this token does not hold the ai:admin capability");
        const b = await bodyJson(req).catch(() => ({}) as Record<string, unknown>);
        const kind = ["rerank", "embed", "decision"].includes(String(b.kind)) ? (String(b.kind) as Kind) : undefined;
        return json({
          cleared: kind ?? "all",
          generations: await clearCache(env, kind, String(b.why ?? "manual clear")),
        });
      }
      if (path === "/cache" && req.method === "GET") {
        if (!(await authorized(env, req, "ai:usage")))
          return err(403, "this token does not hold the ai:usage capability");
        return json({
          generations: {
            all: (await kvGet(env, "cache:gen:all")) ?? "1",
            rerank: await cacheGen(env, "rerank"),
            embed: await cacheGen(env, "embed"),
            decision: await cacheGen(env, "decision"),
          },
          today: {
            hits: await meterGet(env, `cache:hits:${today()}`),
            misses: await meterGet(env, `cache:misses:${today()}`),
            embeds_stored: await meterGet(env, `embeds:stored:${today()}`),
            embeds_queued: await meterGet(env, `embeds:queued:${today()}`),
          },
          atlas_store: env.TURSO_ATLAS_TOKEN ? "turso shard" : "kv queue (TURSO_ATLAS_TOKEN not set)",
        });
      }
      if (path === "/providers" && req.method === "GET") {
        if (!(await authorized(env, req, "ai:usage")))
          return err(403, "this token does not hold the ai:usage capability");
        return json(await runChecks(env));
      }
      if (path === "/check" && req.method === "POST") {
        if (!(await authorized(env, req, "ai:admin")))
          return err(403, "this token does not hold the ai:admin capability");
        return json(await runChecks(env));
      }
      if (path === "/pool" && req.method === "GET") {
        if (!(await authorized(env, req, "ai:usage")))
          return err(403, "this token does not hold the ai:usage capability");
        return json({ pool: await poolConfig(env), free_tiers: FREE_TIERS, daily_cap_usd_per_provider: capUsd(env) });
      }
      if (path === "/pool" && req.method === "POST") {
        if (!(await authorized(env, req, "ai:admin")))
          return err(403, "this token does not hold the ai:admin capability");
        const b = await bodyJson(req);
        const cfg = await poolConfig(env);
        const changes: string[] = [];
        for (const [name, patch] of Object.entries(b)) {
          if (!cfg[name] || typeof patch !== "object" || patch === null) continue;
          const before = { ...cfg[name] };
          cfg[name] = { ...cfg[name], ...(patch as Partial<PoolEntry>) };
          if (JSON.stringify(before) !== JSON.stringify(cfg[name])) {
            changes.push(`${name}: ${JSON.stringify(before)} -> ${JSON.stringify(cfg[name])}`);
          }
        }
        if (env.GEMINI_ENABLED !== "1") cfg.gemini = { enabled: false, favor: 0, mode: "disabled" };
        await kvPut(env, "pool:config", JSON.stringify(cfg));
        for (const c of changes) await emitEvent(env, "pool.change", `AI pool changed — ${c}`, { change: c });
        return json({ pool: cfg, changes });
      }
      if (path === "/usage" && req.method === "POST") {
        if (!(await authorized(env, req, "ai:usage")))
          return err(403, "this token does not hold the ai:usage capability");
        const day = today();
        const providers: Record<string, unknown> = {};
        for (const p of Object.keys(DEFAULT_POOL)) {
          providers[p] = {
            estimated_spend_usd: await meterGet(env, `spend:${day}:${p}`),
            calls:
              (await meterGet(env, `calls:${day}:${p}:rerank`)) +
              (await meterGet(env, `calls:${day}:${p}:embed`)) +
              (await meterGet(env, `calls:${day}:${p}:decision`)),
            cooling_down: Boolean(await kvGet(env, `cooldown:${p}`)),
            free_tier: FREE_TIERS[p] ?? null,
          };
        }
        const gst = await gpuState(env);
        return json({
          day,
          daily_cap_usd_per_provider: capUsd(env),
          providers,
          gpu: {
            on: gst.on,
            spend_month_usd: gst.spend_month_usd,
            free_remaining_usd: gpuFreeCreditsUsd(env) - gst.spend_month_usd,
          },
        });
      }
      if (path === "/gpu-tuning" && req.method === "GET") {
        if (!(await authorized(env, req, "ai:usage")))
          return err(403, "this token does not hold the ai:usage capability");
        const config = await gpuTuningConfig(env);
        return json({ config, cadence: reviewCadence(config), review_due: reviewDue(config) });
      }
      if (path === "/gpu-tuning" && req.method === "POST") {
        if (!(await authorized(env, req, "ai:admin")))
          return err(403, "this token does not hold the ai:admin capability");
        const b = await bodyJson(req);
        const o = (b.observations ?? {}) as Record<string, unknown>;
        const num = (k: string) => (typeof o[k] === "number" && Number.isFinite(o[k]) ? (o[k] as number) : NaN);
        const observations: GpuObservations = {
          idle_billed_ratio: num("idle_billed_ratio"),
          queue_wait_p95_seconds: num("queue_wait_p95_seconds"),
          utilization: num("utilization"),
        };
        if (Object.values(observations).some((v) => Number.isNaN(v)))
          return err(
            400,
            "gpu-tuning needs observations {idle_billed_ratio, queue_wait_p95_seconds, utilization} as numbers",
          );
        const before = await gpuTuningConfig(env);
        const gst = await gpuState(env);
        const billed = num("billed_seconds");
        const calls = num("calls");
        const zeroBilled =
          observations.utilization === 0 &&
          ((Number.isFinite(billed) && billed === 0) ||
            (Number.isFinite(calls) && calls === 0) ||
            (!gst.on && gst.spend_month_usd === 0));
        // Zero billed activity: utilization 0 is absence of evidence,
        // not inefficiency; do not raise the start threshold.
        const tuned = zeroBilled ? { ...before } : tuneGpu(before, observations);
        tuned.max_runtime_seconds = Math.min(tuned.max_runtime_seconds, 1800);
        if (b.reviewed === true) tuned.last_review_on = today();
        await kvPut(env, "gpu:tuning", JSON.stringify(tuned));
        await emitEvent(
          env,
          "gpu.tuning",
          `GPU tuning review: min_queue_to_start ${before.min_queue_to_start} -> ${tuned.min_queue_to_start}${zeroBilled ? " (zero billed activity; unchanged)" : ""}`,
          {
            before,
            after: tuned,
            observations,
            zero_billed: zeroBilled,
          },
        );
        return json({
          config: tuned,
          cadence: reviewCadence(tuned),
          review_due: reviewDue(tuned),
          zero_billed: zeroBilled,
        });
      }
      if (path === "/queries" && req.method === "GET") {
        if (!(await authorized(env, req, "ai:usage")))
          return err(403, "this token does not hold the ai:usage capability");
        const limit = Math.min(200, Number(url.searchParams.get("limit") ?? "50") || 50);
        const rows = (await listKv(env, "query:", limit)) as Record<string, unknown>[];
        // Summary by default: full records carry up to 8 KB of params
        // each and truncated in transit above ~8 KB total (#37476).
        // ?full=1 returns the stored record verbatim.
        const queries =
          url.searchParams.get("full") === "1" ? rows : rows.map(({ params: _p, meta: _m, ...rest }) => rest);
        return json({ queries });
      }
      if (path === "/events" && req.method === "GET") {
        if (!(await authorized(env, req, "ai:usage")))
          return err(403, "this token does not hold the ai:usage capability");
        const limit = Math.min(200, Number(url.searchParams.get("limit") ?? "50") || 50);
        return json({ events: await listKv(env, "event:", limit) });
      }
      return err(
        404,
        "routes: POST /rerank /embed /decision /search/preprocess /search/rerank /search/venues /search/venues/stream /search/activity /batch/submit /batch/claim /batch/:id/release /batch/:id/complete /usage /pool /check /cache/clear /gpu-tuning, GET /providers /pool /queries /events /cache /gpu-tuning /search/leaderboard /batch/:id /api/doc /health",
      );
    } catch (e) {
      const status = e instanceof ProviderError ? e.status : 500;
      return err(status, e instanceof Error ? e.message : String(e));
    }
  },

  /** Crons: 5-minute GPU spend/idle tick (aggressive off), hourly
   *  free-tier rollover + provider/CF checks. */
  async scheduled(event: ScheduledEvent, env: Env, ctx: ExecutionContext): Promise<void> {
    ctx.waitUntil(
      (async () => {
        // Other pools are generally up; GPU stays on only while busy.
        await gpuTick(env, { otherPoolCanHandle: true, queued: 0 }).catch(() => undefined);
        if (event.cron === "7 * * * *") {
          const r = await runChecks(env);
          await kvPut(env, "checks:last", JSON.stringify(r), 60 * 60 * 24 * 7);
        }
      })(),
    );
  },
};
export default worker;
