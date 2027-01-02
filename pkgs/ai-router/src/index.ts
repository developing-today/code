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

export interface Env {
  AI: Ai;
  METER?: KVNamespace;
  AI_ROUTER_TOKENS?: string;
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
}

export const ATLAS_MODEL = "Snowflake/snowflake-arctic-embed-m-v2.0";
export const ATLAS_DIMS = 768;

type Cap = "ai:rerank" | "ai:embed" | "ai:decision" | "ai:batch" | "ai:usage" | "ai:admin";
export type Provider =
  | "workers-ai" | "voyage" | "cohere" | "openai" | "anthropic"
  | "jev" | "opencode" | "groq" | "mistral" | "gemini" | "atlas-service";
type Kind = "rerank" | "embed" | "decision";

/** USD per 1M input tokens (output where it differs), census 2027-01-02. */
export const PRICE: Record<string, { in: number; out?: number }> = {
  "workers-ai:rerank": { in: 0.003 }, "voyage:rerank": { in: 0.02 },
  "cohere:rerank": { in: 0.02 },
  "workers-ai:embed": { in: 0.012 }, "voyage:embed": { in: 0.02 },
  "cohere:embed": { in: 0.08 }, "openai:embed": { in: 0.02 },
  "atlas-service:embed": { in: 0 },
  "workers-ai:decision": { in: 0.038 }, "jev:decision": { in: 0.042 },
  "opencode:decision": { in: 0 }, "groq:decision": { in: 0 },
  "mistral:decision": { in: 0.15, out: 0.6 },
  "openai:decision": { in: 0.1, out: 0.4 },
  "anthropic:decision": { in: 1, out: 5 },
  "gemini:decision": { in: 0.1, out: 0.4 },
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
  return new Response(JSON.stringify(data), { status, headers: { "content-type": "application/json" } });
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
  try { table = JSON.parse(env.AI_ROUTER_TOKENS) as Record<string, string[]>; } catch { return false; }
  for (const [token, caps] of Object.entries(table)) {
    if (await tokenEq(given, token)) return caps.includes(cap) || caps.includes("ai:*");
  }
  return false;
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

export interface QueryRecord {
  id: string; ts: string; kind: string; provider: string; model: string;
  status: "ok" | "error"; input_tokens: number; output_tokens: number;
  cost_usd: number; cost_basis: "provider-usage" | "estimated";
  latency_ms: number; routing: string[]; params: unknown; error?: string;
  cache_hit?: boolean; cacheable?: boolean;
}
/** Record every query (redacted params, capped) + cost counters. */
async function recordQuery(env: Env, r: QueryRecord): Promise<void> {
  const capped = JSON.stringify(r).slice(0, 8192);
  await kvPut(env, `query:${r.ts}:${r.id}`, capped, 60 * 60 * 24 * 30);
  await meterAdd(env, `spend:${today()}:${r.provider}`, r.cost_usd);
  await meterAdd(env, `tokens:${today()}:${r.provider}:${r.kind}`, r.input_tokens + r.output_tokens);
  await meterAdd(env, `calls:${today()}:${r.provider}:${r.kind}`, 1);
}

export interface PoolEvent { id: string; ts: string; type: string; message: string; data?: unknown }
/** Pool/free-tier event: KV queue + PM Live feed push when configured. */
export async function emitEvent(env: Env, type: string, message: string, data?: unknown): Promise<PoolEvent> {
  const ev: PoolEvent = { id: uid(), ts: new Date().toISOString(), type, message, data: redact(data) };
  await kvPut(env, `event:${ev.ts}:${ev.id}`, JSON.stringify(ev), 60 * 60 * 24 * 30);
  if (env.PM_LIVE) {
    try {
      await env.PM_LIVE.recordLiveEvents([{
        at: Date.now(), who: "AI router", method: `notifications/${type}`,
        tool: message.slice(0, 160), status: 200, outcome: "done", latencyMs: 0,
        params: { type, message, data: ev.data },
      }]);
    } catch { /* KV queue is the record */ }
  }
  if (env.PM_LIVE_URL) {
    try {
      await fetch(env.PM_LIVE_URL, {
        method: "POST",
        headers: { "content-type": "application/json", ...(env.PM_LIVE_TOKEN ? { authorization: `Bearer ${env.PM_LIVE_TOKEN}` } : {}) },
        body: JSON.stringify({ source: "ai-router", ...ev }),
      });
    } catch { /* KV queue is the record; push is best-effort */ }
  }
  return ev;
}

// --- pool configuration -------------------------------------------------------
export interface PoolEntry { enabled: boolean; favor: number; mode: "free-first" | "cheapest" | "precision" | "disabled" }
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
};
export async function poolConfig(env: Env): Promise<PoolConfig> {
  const raw = await kvGet(env, "pool:config");
  const cfg: PoolConfig = JSON.parse(JSON.stringify(DEFAULT_POOL));
  if (raw) {
    try {
      const saved = JSON.parse(raw) as PoolConfig;
      for (const [k, v] of Object.entries(saved)) if (cfg[k]) cfg[k] = { ...cfg[k], ...v };
    } catch { /* defaults stand */ }
  }
  // Gemini hard gate: disabled unless Drew flips the env switch.
  if (env.GEMINI_ENABLED !== "1") cfg.gemini = { enabled: false, favor: 0, mode: "disabled" };
  return cfg;
}
export function keyed(env: Env, p: Provider): boolean {
  switch (p) {
    case "workers-ai": return Boolean(env.AI);
    case "voyage": return Boolean(env.VOYAGE_API_KEY);
    case "cohere": return Boolean(env.COHERE_API_KEY);
    case "openai": return Boolean(env.OPENAI_API_KEY);
    case "anthropic": return Boolean(env.ANTHROPIC_API_KEY);
    case "jev": return Boolean(env.JEV_API_KEY);
    case "opencode": return opencodeKeys(env).length > 0;
    case "groq": return Boolean(env.GROQ_API_KEY);
    case "mistral": return Boolean(env.MISTRAL_API_KEY);
    case "gemini": return Boolean(env.GEMINI_API_KEY);
    case "atlas-service": return Boolean(env.SERVICE_TOKEN && env.ACCESS_CLIENT_ID && env.ACCESS_CLIENT_SECRET);
  }
}
export function opencodeKeys(env: Env): string[] {
  if (env.OPENCODE_API_KEYS) {
    try {
      const v = JSON.parse(env.OPENCODE_API_KEYS) as unknown;
      if (Array.isArray(v)) return v.map(String).filter(Boolean);
    } catch { /* fall through */ }
    return env.OPENCODE_API_KEYS.split(",").map((s) => s.trim()).filter(Boolean);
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
    ([k, val]) => SECRET_KEY.test(k) || containsSecretKey(val, depth + 1));
}
export function isCacheable(body: Record<string, unknown>): boolean {
  return body.cache !== false && !BLOCKED_TIERS.has(sensitivityOf(body)) && !containsSecretKey(body);
}
function canonical(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(canonical).join(",")}]`;
  if (v && typeof v === "object") {
    return `{${Object.keys(v as object).sort().map((k) =>
      `${JSON.stringify(k)}:${canonical((v as Record<string, unknown>)[k])}`).join(",")}}`;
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
interface CacheEntry<T> { value: T; provider: Provider; model: string; ts: string; cacheable: true }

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
  let best = "misc", score = 0, total = 0;
  for (const [topic, words] of Object.entries(TOPIC_WORDS)) {
    const n = words.reduce((a, w) => a + (t.includes(w) ? 1 : 0), 0);
    total += n;
    if (n > score) { score = n; best = topic; }
  }
  const kind = /```|function |const |import |=>|def |class /.test(text) ? "code"
    : /^\s*[{[]/.test(text) ? "data" : "prose";
  return { topic: best, kind, confidence: total ? Math.round((score / total) * 100) / 100 : 0 };
}

export interface EmbedStoreRecord {
  content_hash: string; space: string; model: string; dims: number;
  vector: number[]; category: string; kind: string; confidence: number;
  sensitivity: string; text: string | null; created_at: string;
}
async function tursoExecute(env: Env, sql: string, args: unknown[]): Promise<void> {
  const host = env.ATLAS_SHARD_HOST ?? "atlas-core-internal-fleet-repos-01-dezren39.aws-us-east-1.turso.io";
  const arg = (v: unknown) => v === null ? { type: "null" }
    : typeof v === "number" && Number.isInteger(v) ? { type: "integer", value: String(v) }
    : typeof v === "number" ? { type: "float", value: v } : { type: "text", value: String(v) };
  const r = await fetch(`https://${host}/v2/pipeline`, {
    method: "POST",
    headers: { authorization: `Bearer ${env.TURSO_ATLAS_TOKEN}`, "content-type": "application/json" },
    body: JSON.stringify({ requests: [
      { type: "execute", stmt: { sql, args: args.map(arg) } }, { type: "close" }] }),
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
  env: Env, texts: string[], vectors: number[][], space: string,
  model: string, sensitivity: string,
): Promise<{ stored: number; queued: number }> {
  const records: EmbedStoreRecord[] = [];
  for (let i = 0; i < texts.length; i++) {
    const cat = categorize(texts[i]);
    records.push({
      content_hash: await sha256hex(texts[i]), space, model,
      dims: vectors[i]?.length ?? 0, vector: vectors[i] ?? [],
      category: cat.topic, kind: cat.kind, confidence: cat.confidence,
      sensitivity: sensitivity || "unspecified",
      text: BLOCKED_TIERS.has(sensitivity) ? null : texts[i].slice(0, 8000),
      created_at: new Date().toISOString(),
    });
  }
  if (env.TURSO_ATLAS_TOKEN) {
    await tursoExecute(env, `CREATE TABLE IF NOT EXISTS router_embeds (
      content_hash TEXT NOT NULL, space TEXT NOT NULL, model TEXT NOT NULL,
      dims INTEGER NOT NULL, vector_json TEXT NOT NULL, category TEXT NOT NULL,
      kind TEXT NOT NULL, confidence REAL, sensitivity TEXT NOT NULL,
      text TEXT, created_at TEXT NOT NULL,
      PRIMARY KEY (content_hash, space, model))`, []);
    for (const r of records) {
      await tursoExecute(env,
        `INSERT OR REPLACE INTO router_embeds VALUES (?,?,?,?,?,?,?,?,?,?,?)`,
        [r.content_hash, r.space, r.model, r.dims, JSON.stringify(r.vector),
         r.category, r.kind, r.confidence, r.sensitivity, r.text, r.created_at]);
    }
    await meterAdd(env, `embeds:stored:${today()}`, records.length);
    return { stored: records.length, queued: 0 };
  }
  for (const r of records) {
    await kvPut(env, `embed-store:${r.space}:${r.content_hash}`, JSON.stringify(r), 60 * 60 * 24 * 90);
  }
  await meterAdd(env, `embeds:queued:${today()}`, records.length);
  return { stored: 0, queued: records.length };
}

class ProviderError extends Error {
  status: number;
  constructor(status: number, message: string) { super(message); this.status = status; }
}
interface Attempt<T> { provider: Provider; model: string; run: () => Promise<{ value: T; inTok?: number; outTok?: number }> }

/**
 * Run a pool: order by favor ratio (then price), skip disabled /
 * unkeyed / cooling / capped, fall through on error. Records the
 * query with automatic cost calculation either way.
 */
async function pool<T>(
  env: Env, kind: Kind, estIn: number, params: unknown, attempts: Attempt<T>[],
  cache?: { keyParams: unknown; cacheable: boolean },
): Promise<{ value: T; provider: Provider; model: string; tried: string[]; cost: number; query_id: string; cache_hit: boolean; cacheable: boolean }> {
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
            id: uid(), ts: new Date().toISOString(), kind, provider: hit.provider,
            model: hit.model, status: "ok", input_tokens: 0, output_tokens: 0,
            cost_usd: 0, cost_basis: "estimated", latency_ms: Date.now() - t0cache,
            routing: ["cache:hit", `${hit.provider}:cached`], params: redact(params),
            cache_hit: true, cacheable: true,
          };
          await recordQuery(env, rec);
          return { value: hit.value, provider: hit.provider, model: hit.model,
            tried: rec.routing, cost: 0, query_id: rec.id, cache_hit: true, cacheable: true };
        }
      } catch { /* corrupt entry = miss */ }
    }
    await meterAdd(env, `cache:misses:${today()}`, 1);
  }
  const ordered = [...attempts].sort((a, b) =>
    (cfg[b.provider]?.favor ?? 0) - (cfg[a.provider]?.favor ?? 0) ||
    (PRICE[`${a.provider}:${kind}`]?.in ?? 0) - (PRICE[`${b.provider}:${kind}`]?.in ?? 0));
  const tried: string[] = [];
  let last: Error | null = null;
  const t0 = Date.now();
  for (const a of ordered) {
    const entry = cfg[a.provider];
    if (!entry?.enabled || entry.mode === "disabled") { tried.push(`${a.provider}:disabled`); continue; }
    if (!keyed(env, a.provider)) { tried.push(`${a.provider}:no-key`); continue; }
    if (await kvGet(env, `cooldown:${a.provider}`)) { tried.push(`${a.provider}:cooldown`); continue; }
    const spent = await meterGet(env, `spend:${today()}:${a.provider}`);
    if (spent + costUsd(a.provider, kind, estIn) > capUsd(env)) { tried.push(`${a.provider}:cap`); continue; }
    try {
      const { value, inTok, outTok } = await a.run();
      tried.push(`${a.provider}:ok`);
      const basis = inTok !== undefined ? "provider-usage" : "estimated";
      const cost = costUsd(a.provider, kind, inTok ?? estIn, outTok ?? 0);
      const rec: QueryRecord = {
        id: uid(), ts: new Date().toISOString(), kind, provider: a.provider, model: a.model,
        status: "ok", input_tokens: inTok ?? estIn, output_tokens: outTok ?? 0,
        cost_usd: cost, cost_basis: basis as QueryRecord["cost_basis"],
        latency_ms: Date.now() - t0, routing: tried, params: redact(params),
      };
      rec.cache_hit = false; rec.cacheable = Boolean(cache?.cacheable);
      await recordQuery(env, rec);
      if (cacheKey) {
        const entry: CacheEntry<T> = { value, provider: a.provider, model: a.model,
          ts: new Date().toISOString(), cacheable: true };
        await kvPut(env, cacheKey, JSON.stringify(entry), 60 * 60 * 24 * (kind === "embed" ? 90 : 30));
      }
      return { value, provider: a.provider, model: a.model, tried, cost,
        query_id: rec.id, cache_hit: false, cacheable: Boolean(cache?.cacheable) };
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
  const rec: QueryRecord = {
    id: uid(), ts: new Date().toISOString(), kind, provider: "none", model: "none",
    status: "error", input_tokens: estIn, output_tokens: 0, cost_usd: 0,
    cost_basis: "estimated", latency_ms: Date.now() - t0, routing: tried,
    params: redact(params), error: last?.message,
  };
  await recordQuery(env, rec);
  throw new ProviderError(502, `all ${kind} providers unavailable (${tried.join(", ")}): ${last?.message ?? "none configured"}`);
}

// --- provider legs -------------------------------------------------------------
async function httpJson(url: string, init: RequestInit, what: string): Promise<any> {
  const resp = await fetch(url, init);
  const body: any = await resp.json().catch(() => ({}));
  if (!resp.ok) throw new ProviderError(resp.status, `${what} HTTP ${resp.status}: ${JSON.stringify(body).slice(0, 200)}`);
  return body;
}
const bearer = (k?: string) => ({ "content-type": "application/json", authorization: `Bearer ${k ?? ""}` });

type Scored = { index: number; score: number }[];
const sortScored = (r: Scored) => r.sort((a, b) => b.score - a.score);

async function rerankWorkersAi(env: Env, query: string, docs: string[]) {
  const r = (await env.AI.run("@cf/baai/bge-reranker-base" as never, {
    query, contexts: docs.map((text) => ({ text })), top_k: docs.length,
  } as never)) as { response?: { id: number; score: number }[] };
  if (!r.response) throw new ProviderError(502, "workers-ai rerank returned no scores");
  return { value: sortScored(r.response.map((x) => ({ index: x.id, score: x.score }))) };
}
async function rerankCohere(env: Env, query: string, docs: string[]) {
  const r = await httpJson("https://api.cohere.com/v2/rerank", {
    method: "POST", headers: bearer(env.COHERE_API_KEY),
    body: JSON.stringify({ model: "rerank-v3.5", query, documents: docs, top_n: docs.length }),
  }, "cohere rerank");
  if (!r.results) throw new ProviderError(502, "cohere rerank returned no results");
  return {
    value: sortScored(r.results.map((x: any) => ({ index: x.index, score: x.relevance_score }))),
    inTok: r.meta?.billed_units?.search_units ? r.meta.billed_units.search_units * 1000 : undefined,
  };
}
async function rerankVoyage(env: Env, query: string, docs: string[]) {
  const r = await httpJson("https://api.voyageai.com/v1/rerank", {
    method: "POST", headers: bearer(env.VOYAGE_API_KEY),
    body: JSON.stringify({ query, documents: docs, model: "rerank-3-lite" }),
  }, "voyage rerank");
  if (!r.data) throw new ProviderError(502, "voyage rerank returned no data");
  return { value: sortScored(r.data.map((x: any) => ({ index: x.index, score: x.relevance_score }))), inTok: r.usage?.total_tokens };
}

async function embedAtlas(env: Env, texts: string[]) {
  const base = env.SERVICE_BASE ?? "https://atlas-search.security.cab";
  const out: number[][] = [];
  for (const query of texts) {
    const r = await httpJson(`${base}/v1/embed`, {
      method: "POST",
      headers: {
        "content-type": "application/json", authorization: `Bearer ${env.SERVICE_TOKEN}`,
        "CF-Access-Client-Id": env.ACCESS_CLIENT_ID ?? "", "CF-Access-Client-Secret": env.ACCESS_CLIENT_SECRET ?? "",
      },
      body: JSON.stringify({ query }),
    }, "atlas embed");
    if (r.model !== ATLAS_MODEL || r.dims !== ATLAS_DIMS || r.vector?.length !== ATLAS_DIMS) {
      throw new ProviderError(502, `atlas embed returned wrong space (${r.model}/${r.dims}), expected ${ATLAS_MODEL}/${ATLAS_DIMS}`);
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
  const r = await httpJson("https://api.cohere.com/v2/embed", {
    method: "POST", headers: bearer(env.COHERE_API_KEY),
    body: JSON.stringify({ model: "embed-v4.0", texts, input_type: "search_document", embedding_types: ["float"] }),
  }, "cohere embed");
  const v = r.embeddings?.float;
  if (!v?.length) throw new ProviderError(502, "cohere embed returned no vectors");
  return { value: v as number[][], inTok: r.meta?.billed_units?.input_tokens };
}
async function embedOpenAi(env: Env, texts: string[]) {
  const r = await httpJson("https://api.openai.com/v1/embeddings", {
    method: "POST", headers: bearer(env.OPENAI_API_KEY),
    body: JSON.stringify({ model: "text-embedding-3-small", input: texts }),
  }, "openai embed");
  if (!r.data?.length) throw new ProviderError(502, "openai embed returned no vectors");
  return { value: r.data.map((x: any) => x.embedding) as number[][], inTok: r.usage?.prompt_tokens };
}
async function embedVoyage(env: Env, texts: string[]) {
  const r = await httpJson("https://api.voyageai.com/v1/embeddings", {
    method: "POST", headers: bearer(env.VOYAGE_API_KEY),
    body: JSON.stringify({ input: texts, model: "voyage-4-lite" }),
  }, "voyage embed");
  if (!r.data?.length) throw new ProviderError(502, "voyage embed returned no vectors");
  return { value: r.data.map((x: any) => x.embedding) as number[][], inTok: r.usage?.total_tokens };
}

export interface DecisionBody {
  state: unknown;
  questions: Record<string, { type: string; instructions: string; criteria?: unknown }>;
  quality?: "fast" | "precision";
}
async function decisionClef(env: Env, body: DecisionBody, model: "clef-flash" | "clef") {
  const r = (await env.AI.run(`@cf/cloudflare/${model}` as never, {
    model, state: body.state, questions: body.questions,
  } as never)) as { answers?: unknown };
  if (!r.answers) throw new ProviderError(502, `${model} returned no answers`);
  return { value: r.answers };
}
async function decisionJev(env: Env, body: DecisionBody) {
  const r = await httpJson("https://api.typesafe.ai/v1/systemone", {
    method: "POST", headers: bearer(env.JEV_API_KEY),
    body: JSON.stringify({ model: "jev-latest", state: body.state, questions: body.questions }),
  }, "jev decision");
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
async function decisionChat(url: string, headers: Record<string, string>, model: string, body: DecisionBody, what: string) {
  const r = await httpJson(url, {
    method: "POST", headers,
    body: JSON.stringify({ model, messages: [{ role: "user", content: decisionPrompt(body) }], temperature: 0 }),
  }, what);
  const text = r.choices?.[0]?.message?.content;
  if (!text) throw new ProviderError(502, `${what} returned no text`);
  return { value: parseAnswers(text), inTok: r.usage?.prompt_tokens, outTok: r.usage?.completion_tokens };
}
async function decisionAnthropic(env: Env, body: DecisionBody) {
  const r = await httpJson("https://api.anthropic.com/v1/messages", {
    method: "POST",
    headers: { "content-type": "application/json", "x-api-key": env.ANTHROPIC_API_KEY ?? "", "anthropic-version": "2023-06-01" },
    body: JSON.stringify({ model: "claude-haiku-4-5", max_tokens: 1024, messages: [{ role: "user", content: decisionPrompt(body) }] }),
  }, "anthropic decision");
  const text = r.content?.find((c: any) => c.type === "text")?.text;
  if (!text) throw new ProviderError(502, "anthropic decision returned no text");
  return { value: parseAnswers(text), inTok: r.usage?.input_tokens, outTok: r.usage?.output_tokens };
}
async function decisionOpencode(env: Env, body: DecisionBody) {
  // One leg per account key; pool accounts in order, first success wins.
  let last: Error | null = null;
  for (const key of opencodeKeys(env)) {
    try {
      return await decisionChat("https://opencode.ai/zen/v1/chat/completions",
        { ...bearer(key), "user-agent": "opencode/1.17.0" }, "big-pickle", body, "opencode decision");
    } catch (e) { last = e as Error; }
  }
  throw last ?? new ProviderError(503, "opencode: no account keys");
}
async function decisionGemini(env: Env, body: DecisionBody) {
  // Present but DISABLED by pool/env gate; never selected by default.
  const r = await httpJson(
    "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash-lite:generateContent", {
      method: "POST",
      headers: { "content-type": "application/json", "x-goog-api-key": env.GEMINI_API_KEY ?? "" },
      body: JSON.stringify({ contents: [{ parts: [{ text: decisionPrompt(body) }] }], generationConfig: { responseMimeType: "application/json" } }),
    }, "gemini decision");
  const text = r.candidates?.[0]?.content?.parts?.[0]?.text;
  if (!text) throw new ProviderError(502, "gemini decision returned no text");
  return { value: parseAnswers(text), inTok: r.usageMetadata?.promptTokenCount, outTok: r.usageMetadata?.candidatesTokenCount };
}

// --- checks: provider health + Cloudflare API + free-tier rollover ------------
const HEALTH: Partial<Record<Provider, (env: Env) => Promise<string>>> = {
  cohere: async (env) => { await httpJson("https://api.cohere.com/v2/models", { headers: bearer(env.COHERE_API_KEY) }, "cohere check"); return "models ok"; },
  openai: async (env) => { await httpJson("https://api.openai.com/v1/models", { headers: bearer(env.OPENAI_API_KEY) }, "openai check"); return "models ok"; },
  anthropic: async (env) => {
    await httpJson("https://api.anthropic.com/v1/models", {
      headers: { "x-api-key": env.ANTHROPIC_API_KEY ?? "", "anthropic-version": "2023-06-01" },
    }, "anthropic check"); return "models ok";
  },
  groq: async (env) => { await httpJson("https://api.groq.com/openai/v1/models", { headers: bearer(env.GROQ_API_KEY) }, "groq check"); return "models ok"; },
  mistral: async (env) => { await httpJson("https://api.mistral.ai/v1/models", { headers: bearer(env.MISTRAL_API_KEY) }, "mistral check"); return "models ok"; },
  opencode: async (env) => {
    const r = await httpJson("https://opencode.ai/zen/v1/models", { headers: bearer(opencodeKeys(env)[0]) }, "opencode check");
    const free = (r.data ?? []).filter((m: any) => String(m.id).includes("free") || m.id === "big-pickle").length;
    return `models ok, ${free} free models listed, ${opencodeKeys(env).length} account key(s)`;
  },
  voyage: async (env) => { await httpJson("https://api.voyageai.com/v1/models", { headers: bearer(env.VOYAGE_API_KEY) }, "voyage check"); return "models ok"; },
};
/** Cloudflare-based check where the API makes it possible. */
async function cloudflareCheck(env: Env): Promise<string> {
  if (!env.CF_API_TOKEN || !env.CF_ACCOUNT_ID) return "not configured (CF_API_TOKEN/CF_ACCOUNT_ID)";
  const r = await httpJson(
    `https://api.cloudflare.com/client/v4/accounts/${env.CF_ACCOUNT_ID}/ai/models/search?per_page=1`,
    { headers: bearer(env.CF_API_TOKEN) }, "cloudflare ai check");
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
      try { status = await HEALTH[p]!(env); } catch (e) { status = `check failed: ${(e as Error).message}`; }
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
      await emitEvent(env, "freetier.rollover",
        `${p} free tier rolled (${ft.period}): ${ft.allowance}`, { provider: p, period: ft.period, from: prev, to: cur });
    }
    await kvPut(env, key, cur);
  }
  let cf = "";
  try { cf = await cloudflareCheck(env); } catch (e) { cf = `check failed: ${(e as Error).message}`; }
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
  } catch { /* probe is best-effort */ }
  return { providers, cloudflare: cf, rolled_over: rolled,
    atlas_version: atlasVersion || null, checked_at: new Date().toISOString() };
}

// --- batch (submit/retrieve over the same pools) -------------------------------
interface BatchJob {
  id: string; state: "accumulating" | "done" | "failed"; created_at: string;
  items: { id: string; kind: Kind; payload: any }[];
  results?: Record<string, unknown>; error?: string;
}
async function runKind(env: Env, kind: Kind, payload: any): Promise<unknown> {
  // Reuse route handlers by direct dispatch through fetch().
  const path = kind === "rerank" ? "/rerank" : kind === "embed" ? "/embed" : "/decision";
  const token = Object.keys(JSON.parse(env.AI_ROUTER_TOKENS ?? "{}"))[0] ?? "";
  const resp = await worker.fetch(new Request(`https://ai-router.internal${path}`, {
    method: "POST", headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify(payload),
  }), env);
  const body = await resp.json();
  if (!resp.ok) throw new ProviderError(resp.status, JSON.stringify(body).slice(0, 300));
  return body;
}
async function processBatch(env: Env, job: BatchJob): Promise<BatchJob> {
  const results: Record<string, unknown> = {};
  for (const item of job.items) {
    try { results[item.id] = await runKind(env, item.kind, item.payload); }
    catch (e) { results[item.id] = { error: (e as Error).message }; }
  }
  job.state = "done"; job.results = results;
  await kvPut(env, `batch:${job.id}`, JSON.stringify(job), 60 * 60 * 24 * 7);
  return job;
}

// --- routes ---------------------------------------------------------------------
async function bodyJson(req: Request): Promise<Record<string, unknown>> {
  try {
    const v = (await req.json()) as unknown;
    if (typeof v !== "object" || v === null) throw new Error("not object");
    return v as Record<string, unknown>;
  } catch { throw new ProviderError(400, "request body must be a JSON object"); }
}
async function listKv(env: Env, prefix: string, limit: number): Promise<unknown[]> {
  if (!env.METER) return [];
  const { keys } = await env.METER.list({ prefix, limit: 1000 });
  const names = keys.map((k) => k.name).sort().reverse().slice(0, limit);
  const out: unknown[] = [];
  for (const n of names) {
    const v = await env.METER.get(n);
    if (v) { try { out.push(JSON.parse(v)); } catch { /* skip */ } }
  }
  return out;
}

const worker = {
  async fetch(req: Request, env: Env, ctx?: ExecutionContext): Promise<Response> {
    const url = new URL(req.url);
    const path = url.pathname.replace(/\/$/, "") || "/";
    if (path === "/health" || path === "/version") {
      return json({ ok: true, service: "ai-router", version: env.VERSION ?? "unknown", gemini: env.GEMINI_ENABLED === "1" ? "enabled" : "disabled" });
    }
    try {
      if (path === "/rerank" && req.method === "POST") {
        if (!(await authorized(env, req, "ai:rerank"))) return err(403, "this token does not hold the ai:rerank capability");
        const b = await bodyJson(req);
        const query = String(b.query ?? "");
        const docs = Array.isArray(b.documents) ? b.documents.map(String) : [];
        if (!query || !docs.length) return err(400, "rerank needs a query and at least one document");
        if (docs.length > 200) return err(400, "rerank takes at most 200 documents");
        const tokens = estTokens(query + docs.join(" "));
        const { value, provider, model, tried, cost, query_id, cache_hit, cacheable } = await pool(env, "rerank", tokens, b, [
          { provider: "workers-ai", model: "@cf/baai/bge-reranker-base", run: () => rerankWorkersAi(env, query, docs) },
          { provider: "cohere", model: "rerank-v3.5", run: () => rerankCohere(env, query, docs) },
          { provider: "voyage", model: "rerank-3-lite", run: () => rerankVoyage(env, query, docs) },
        ], { keyParams: { query, documents: docs }, cacheable: isCacheable(b) });
        const topK = typeof b.top_k === "number" ? Math.max(1, Math.min(docs.length, b.top_k)) : docs.length;
        return json({
          results: value.slice(0, topK).map((r) => ({ index: r.index, score: r.score, document: docs[r.index] })),
          provider, model, routing: tried, estimated_cost_usd: cost, query_id,
          cache: { cacheable, hit: cache_hit },
        });
      }

      if (path === "/embed" && req.method === "POST") {
        if (!(await authorized(env, req, "ai:embed"))) return err(403, "this token does not hold the ai:embed capability");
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
        if (!attempt) return err(400, `unknown embed space "${space}": use "atlas" (default, matches stored Atlas vectors), "bge-m3", "cohere", "openai", or "voyage" for shadow/migration only`);
        const { value, provider, model, tried, cost, query_id, cache_hit, cacheable } =
          await pool(env, "embed", tokens, b, [attempt],
            { keyParams: { texts, space, pinned: space === "atlas" ? `${ATLAS_MODEL}/${ATLAS_DIMS}` : space },
              cacheable: isCacheable(b) });
        // Store all embeds in Atlas + auto-categorize, never blocking.
        const storing = storeEmbeds(env, texts, value, space, model, sensitivityOf(b))
          .catch(async (e) => { await emitEvent(env, "embed.store_failed",
            `Atlas embed store failed: ${(e as Error).message}`, { space }); });
        if (ctx) ctx.waitUntil(storing); else void storing;
        return json({
          space, model, dims: value[0]?.length ?? 0, vectors: value, provider,
          routing: tried, estimated_cost_usd: cost, query_id,
          cache: { cacheable, hit: cache_hit }, atlas_store: "queued",
          warning: space === "atlas" ? undefined : "this space does not match stored Atlas vectors; use for shadow A/B or migration re-embed only",
        });
      }

      if (path === "/decision" && req.method === "POST") {
        if (!(await authorized(env, req, "ai:decision"))) return err(403, "this token does not hold the ai:decision capability");
        const b = (await bodyJson(req)) as unknown as DecisionBody;
        if (b.state === undefined || !b.questions || !Object.keys(b.questions).length) {
          return err(400, "decision needs a state and at least one typed question");
        }
        const tokens = estTokens(JSON.stringify(b.state) + JSON.stringify(b.questions));
        const clefFirst = b.quality === "precision" ? "clef" : "clef-flash";
        const clefSecond = clefFirst === "clef" ? "clef-flash" : "clef";
        const { value, provider, model, tried, cost, query_id, cache_hit, cacheable } = await pool(env, "decision", tokens, b, [
          { provider: "workers-ai", model: clefFirst, run: () => decisionClef(env, b, clefFirst as "clef" | "clef-flash") },
          { provider: "opencode", model: "big-pickle", run: () => decisionOpencode(env, b) },
          { provider: "groq", model: "llama-3.3-70b-versatile", run: () => decisionChat("https://api.groq.com/openai/v1/chat/completions", bearer(env.GROQ_API_KEY), "llama-3.3-70b-versatile", b, "groq decision") },
          { provider: "jev", model: "jev-latest", run: () => decisionJev(env, b) },
          { provider: "workers-ai", model: clefSecond, run: () => decisionClef(env, b, clefSecond as "clef" | "clef-flash") },
          { provider: "mistral", model: "mistral-small-latest", run: () => decisionChat("https://api.mistral.ai/v1/chat/completions", bearer(env.MISTRAL_API_KEY), "mistral-small-latest", b, "mistral decision") },
          { provider: "openai", model: "gpt-5-nano", run: () => decisionChat("https://api.openai.com/v1/chat/completions", bearer(env.OPENAI_API_KEY), "gpt-5-nano", b, "openai decision") },
          { provider: "anthropic", model: "claude-haiku-4-5", run: () => decisionAnthropic(env, b) },
          { provider: "gemini", model: "gemini-2.5-flash-lite", run: () => decisionGemini(env, b) },
        ], { keyParams: { state: b.state, questions: b.questions, quality: b.quality ?? "fast" },
             cacheable: isCacheable(b as unknown as Record<string, unknown>) });
        return json({ answers: value, provider, model, routing: tried,
          estimated_cost_usd: cost, query_id, cache: { cacheable, hit: cache_hit } });
      }

      if (path === "/batch/submit" && req.method === "POST") {
        if (!(await authorized(env, req, "ai:batch"))) return err(403, "this token does not hold the ai:batch capability");
        const b = await bodyJson(req);
        const items = Array.isArray(b.items) ? b.items as BatchJob["items"] : [];
        if (!items.length || items.length > 500) return err(400, "batch submit needs 1..500 items {id, kind, payload}");
        const job: BatchJob = { id: uid(), state: "accumulating", created_at: new Date().toISOString(), items };
        await kvPut(env, `batch:${job.id}`, JSON.stringify(job), 60 * 60 * 24 * 7);
        if (ctx) ctx.waitUntil(processBatch(env, job));
        return json({ job_id: job.id, state: job.state, items: items.length }, 202);
      }
      const batchMatch = path.match(/^\/batch\/([\w-]+)(\/retrieve)?$/);
      if (batchMatch && (req.method === "GET" || req.method === "POST")) {
        if (!(await authorized(env, req, "ai:batch"))) return err(403, "this token does not hold the ai:batch capability");
        const raw = await kvGet(env, `batch:${batchMatch[1]}`);
        if (!raw) return err(404, "no such batch job (results expire after 7 days)");
        let job = JSON.parse(raw) as BatchJob;
        if (job.state === "accumulating") job = await processBatch(env, job);
        return json(job);
      }

      if (path === "/cache/clear" && req.method === "POST") {
        if (!(await authorized(env, req, "ai:admin"))) return err(403, "this token does not hold the ai:admin capability");
        const b = await bodyJson(req).catch(() => ({} as Record<string, unknown>));
        const kind = ["rerank", "embed", "decision"].includes(String(b.kind)) ? String(b.kind) as Kind : undefined;
        return json({ cleared: kind ?? "all", generations: await clearCache(env, kind, String(b.why ?? "manual clear")) });
      }
      if (path === "/cache" && req.method === "GET") {
        if (!(await authorized(env, req, "ai:usage"))) return err(403, "this token does not hold the ai:usage capability");
        return json({
          generations: { all: (await kvGet(env, "cache:gen:all")) ?? "1",
            rerank: await cacheGen(env, "rerank"), embed: await cacheGen(env, "embed"),
            decision: await cacheGen(env, "decision") },
          today: { hits: await meterGet(env, `cache:hits:${today()}`),
            misses: await meterGet(env, `cache:misses:${today()}`),
            embeds_stored: await meterGet(env, `embeds:stored:${today()}`),
            embeds_queued: await meterGet(env, `embeds:queued:${today()}`) },
          atlas_store: env.TURSO_ATLAS_TOKEN ? "turso shard" : "kv queue (TURSO_ATLAS_TOKEN not set)",
        });
      }
      if (path === "/providers" && req.method === "GET") {
        if (!(await authorized(env, req, "ai:usage"))) return err(403, "this token does not hold the ai:usage capability");
        return json(await runChecks(env));
      }
      if (path === "/check" && req.method === "POST") {
        if (!(await authorized(env, req, "ai:admin"))) return err(403, "this token does not hold the ai:admin capability");
        return json(await runChecks(env));
      }
      if (path === "/pool" && req.method === "GET") {
        if (!(await authorized(env, req, "ai:usage"))) return err(403, "this token does not hold the ai:usage capability");
        return json({ pool: await poolConfig(env), free_tiers: FREE_TIERS, daily_cap_usd_per_provider: capUsd(env) });
      }
      if (path === "/pool" && req.method === "POST") {
        if (!(await authorized(env, req, "ai:admin"))) return err(403, "this token does not hold the ai:admin capability");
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
        if (!(await authorized(env, req, "ai:usage"))) return err(403, "this token does not hold the ai:usage capability");
        const day = today();
        const providers: Record<string, unknown> = {};
        for (const p of Object.keys(DEFAULT_POOL)) {
          providers[p] = {
            estimated_spend_usd: await meterGet(env, `spend:${day}:${p}`),
            calls: await meterGet(env, `calls:${day}:${p}:rerank`) + await meterGet(env, `calls:${day}:${p}:embed`) + await meterGet(env, `calls:${day}:${p}:decision`),
            cooling_down: Boolean(await kvGet(env, `cooldown:${p}`)),
            free_tier: FREE_TIERS[p] ?? null,
          };
        }
        return json({ day, daily_cap_usd_per_provider: capUsd(env), providers });
      }
      if (path === "/queries" && req.method === "GET") {
        if (!(await authorized(env, req, "ai:usage"))) return err(403, "this token does not hold the ai:usage capability");
        const limit = Math.min(200, Number(url.searchParams.get("limit") ?? "50") || 50);
        return json({ queries: await listKv(env, "query:", limit) });
      }
      if (path === "/events" && req.method === "GET") {
        if (!(await authorized(env, req, "ai:usage"))) return err(403, "this token does not hold the ai:usage capability");
        const limit = Math.min(200, Number(url.searchParams.get("limit") ?? "50") || 50);
        return json({ events: await listKv(env, "event:", limit) });
      }
      return err(404, "routes: POST /rerank /embed /decision /batch/submit /usage /pool /check /cache/clear, GET /providers /pool /queries /events /cache /batch/:id /health");
    } catch (e) {
      const status = e instanceof ProviderError ? e.status : 500;
      return err(status, e instanceof Error ? e.message : String(e));
    }
  },

  /** Cloudflare cron: free-tier rollover + provider/CF checks. */
  async scheduled(_event: ScheduledEvent, env: Env, ctx: ExecutionContext): Promise<void> {
    ctx.waitUntil((async () => {
      const r = await runChecks(env);
      await kvPut(env, "checks:last", JSON.stringify(r), 60 * 60 * 24 * 7);
    })());
  },
};
export default worker;
