// Batch-first AI job layer.
//
// Drew's directive (2027-01-02): "ensure you enable and encourage
// batching maybe submit retrieve to encourage further and batch across
// sessions when possible."
//
// Encouragement is structural, not advisory:
// - routeFor() defaults every non-interactive request to the batch
//   route; synchronous execution requires an explicit latency flag.
// - Submissions from any session/client coalesce into one provider
//   batch per (kind, provider, model) during an accumulation window,
//   so ten sessions asking for one decision each pay one batch.
// - Submit returns immediately with a job id; results are retrieved
//   later. Idempotency keys make resubmission free. Results expire
//   after a TTL so stored payloads do not accumulate forever.

export type JobKind = "rerank" | "embed" | "decision" | "enrich" | "generate";
export type Route = "batch" | "sync";
export type JobState = "accumulating" | "submitted" | "running" | "done" | "failed" | "expired";

export interface BatchItem {
  /** Caller-chosen id, echoed back with the result. */
  id: string;
  /** Provider-shaped request payload for this item. */
  payload: unknown;
  /** Session/client that submitted it; coalescing crosses sessions. */
  session: string;
}

export interface BatchJob {
  id: string;
  kind: JobKind;
  provider: string;
  model: string;
  state: JobState;
  items: BatchItem[];
  /** Sessions that contributed items to this coalesced job. */
  sessions: string[];
  idempotencyKey: string;
  createdAt: number;
  /** Results are retrievable until this epoch-ms instant. */
  expiresAt: number;
  providerJobId?: string;
  results?: Record<string, unknown>;
  error?: string;
}

export interface RouteRequest {
  kind: JobKind;
  /** True only when a human is waiting on this exact answer now. */
  latencyCritical?: boolean;
  /** Interactive kinds default sync only when latencyCritical is set. */
  interactive?: boolean;
}

/**
 * Encouragement default: batch unless the caller explicitly flags
 * latency. Rerank/embed on a live search path pass latencyCritical;
 * enrichment, tagging, decision sweeps and backfill never do.
 */
export function routeFor(req: RouteRequest): Route {
  return req.latencyCritical ? "sync" : "batch";
}

export const DEFAULT_WINDOW_MS = 60_000;
export const DEFAULT_MAX_ITEMS = 500;
export const DEFAULT_RESULT_TTL_MS = 7 * 24 * 3600_000;

/** Stable stringify: object keys sorted at every depth. */
export function canonical(value: unknown): string {
  if (value === null || typeof value !== "object") return JSON.stringify(value) ?? "null";
  if (Array.isArray(value)) return `[${value.map(canonical).join(",")}]`;
  const entries = Object.entries(value as Record<string, unknown>)
    .filter(([, v]) => v !== undefined)
    .sort(([a], [b]) => (a < b ? -1 : 1));
  return `{${entries.map(([k, v]) => `${JSON.stringify(k)}:${canonical(v)}`).join(",")}}`;
}

/** FNV-1a 64-bit over the canonical form; collision risk is acceptable
 * for dedupe (a collision returns the earlier job, never wrong data
 * for a different payload shape because kind/provider/model are in
 * the hashed material). */
export function idempotencyKey(kind: string, provider: string, model: string, items: BatchItem[]): string {
  const material = canonical({ kind, provider, model, items: items.map((i) => ({ id: i.id, payload: i.payload })) });
  let h1 = 0xcbf29ce484222325n;
  const prime = 0x100000001b3n;
  const mask = (1n << 64n) - 1n;
  for (let i = 0; i < material.length; i++) {
    h1 ^= BigInt(material.charCodeAt(i));
    h1 = (h1 * prime) & mask;
  }
  return `idem-${h1.toString(16).padStart(16, "0")}`;
}

export interface CoalescerOptions {
  windowMs?: number;
  maxItems?: number;
  resultTtlMs?: number;
  now?: () => number;
  newId?: () => string;
}

/**
 * Cross-session accumulation. submit() either joins the open job for
 * (kind, provider, model) or opens a new one. A job is ready to flush
 * to the provider when its window closes or it fills. The caller
 * (Worker cron / alarm / next submit) calls dueJobs() and hands each
 * to a provider adapter; submit() itself never blocks on a provider.
 */
export class Coalescer {
  private open = new Map<string, BatchJob>();
  private byId = new Map<string, BatchJob>();
  private byIdem = new Map<string, BatchJob>();
  private windowMs: number;
  private maxItems: number;
  private ttlMs: number;
  private now: () => number;
  private newId: () => string;

  constructor(opts: CoalescerOptions = {}) {
    this.windowMs = opts.windowMs ?? DEFAULT_WINDOW_MS;
    this.maxItems = opts.maxItems ?? DEFAULT_MAX_ITEMS;
    this.ttlMs = opts.resultTtlMs ?? DEFAULT_RESULT_TTL_MS;
    this.now = opts.now ?? Date.now;
    this.newId = opts.newId ?? (() => `job-${crypto.randomUUID()}`);
  }

  submit(kind: JobKind, provider: string, model: string, items: BatchItem[]): BatchJob {
    const key = idempotencyKey(kind, provider, model, items);
    const prior = this.byIdem.get(key);
    if (prior && prior.state !== "expired" && prior.state !== "failed") return prior;

    const slot = `${kind}\0${provider}\0${model}`;
    let job = this.open.get(slot);
    if (!job || job.state !== "accumulating" || this.now() - job.createdAt >= this.windowMs) {
      job = {
        id: this.newId(),
        kind,
        provider,
        model,
        state: "accumulating",
        items: [],
        sessions: [],
        idempotencyKey: key,
        createdAt: this.now(),
        expiresAt: this.now() + this.ttlMs,
      };
      this.open.set(slot, job);
      this.byId.set(job.id, job);
    }
    for (const item of items) {
      if (!job.items.some((i) => i.id === item.id && i.session === item.session)) job.items.push(item);
      if (!job.sessions.includes(item.session)) job.sessions.push(item.session);
    }
    this.byIdem.set(key, job);
    return job;
  }

  /** Jobs whose window closed or that filled up; marks them submitted
   * so later submits open a fresh accumulation window. */
  dueJobs(): BatchJob[] {
    const due: BatchJob[] = [];
    for (const [slot, job] of this.open) {
      if (
        job.state === "accumulating" &&
        (this.now() - job.createdAt >= this.windowMs || job.items.length >= this.maxItems)
      ) {
        job.state = "submitted";
        this.open.delete(slot);
        due.push(job);
      }
    }
    return due;
  }

  get(id: string): BatchJob | undefined {
    const job = this.byId.get(id);
    if (job && job.state === "done" && this.now() > job.expiresAt) {
      job.state = "expired";
      job.results = undefined;
    }
    return job;
  }

  complete(id: string, results: Record<string, unknown>): BatchJob {
    const job = this.mustGet(id);
    job.state = "done";
    job.results = results;
    job.expiresAt = this.now() + this.ttlMs;
    return job;
  }

  fail(id: string, error: string): BatchJob {
    const job = this.mustGet(id);
    job.state = "failed";
    job.error = error;
    return job;
  }

  private mustGet(id: string): BatchJob {
    const job = this.byId.get(id);
    if (!job) throw new Error(`unknown batch job ${id}`);
    return job;
  }
}
