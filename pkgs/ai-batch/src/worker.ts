// Worker surface for the batch layer: submit returns immediately,
// retrieve polls. This is the encouragement made concrete — the
// cheapest route is also the easiest one to call.
//
//   POST /batch/submit        {kind, provider, model, session, items[]}
//   GET  /batch/:id           job state (+ results when done)
//   POST /batch/flush         submit every due coalesced job to its provider
//   POST /batch/:id/retrieve  poll provider once, store results when done
//
// Storage is a KV-shaped interface (get/put with expirationTtl), so
// the deployed Worker binds KV and tests bind a Map. Provider keys
// are resolved by name through the injected resolver; no secret
// values live in this package.

import { Coalescer, routeFor, type BatchJob, type JobKind } from "./index.ts";
import type { ProviderAdapter } from "./providers.ts";

export interface BatchStore {
  get(key: string): Promise<string | null>;
  put(key: string, value: string, opts?: { expirationTtl?: number }): Promise<void>;
}

export interface BatchWorkerDeps {
  store: BatchStore;
  adapters: Record<string, ProviderAdapter>;
  /** Resolve a provider API key by provider name (secrets door). */
  keyFor: (provider: string) => Promise<string>;
  coalescer?: Coalescer;
  resultTtlSeconds?: number;
}

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });

export function createBatchWorker(deps: BatchWorkerDeps) {
  const coalescer = deps.coalescer ?? new Coalescer();
  const ttl = deps.resultTtlSeconds ?? 7 * 24 * 3600;

  async function persist(job: BatchJob): Promise<void> {
    await deps.store.put(`job:${job.id}`, JSON.stringify(job), { expirationTtl: ttl });
  }
  async function load(id: string): Promise<BatchJob | null> {
    const raw = await deps.store.get(`job:${id}`);
    return raw ? (JSON.parse(raw) as BatchJob) : null;
  }

  async function flushDue(): Promise<BatchJob[]> {
    const flushed: BatchJob[] = [];
    for (const job of coalescer.dueJobs()) {
      const adapter = deps.adapters[job.provider];
      if (!adapter) {
        coalescer.fail(job.id, `no batch adapter for provider ${job.provider}`);
      } else {
        try {
          job.providerJobId = await adapter.submit(job, await deps.keyFor(job.provider));
          job.state = "running";
        } catch (err) {
          coalescer.fail(job.id, err instanceof Error ? err.message : String(err));
        }
      }
      await persist(job);
      flushed.push(job);
    }
    return flushed;
  }

  return {
    async fetch(req: Request): Promise<Response> {
      const url = new URL(req.url);
      if (req.method === "POST" && url.pathname === "/batch/submit") {
        const body: any = await req.json().catch(() => null);
        if (!body?.kind || !body?.provider || !body?.model || !Array.isArray(body.items) || body.items.length === 0) {
          return json({ error: "submit needs kind, provider, model and a non-empty items array" }, 400);
        }
        const route = routeFor({ kind: body.kind as JobKind, latencyCritical: body.latencyCritical === true });
        if (route === "sync") {
          return json(
            { route, error: "latency-flagged requests use the synchronous router route, not batch submit" },
            409,
          );
        }
        const session = String(body.session ?? "anonymous");
        const items = body.items.map((i: any) => ({ id: String(i.id), payload: i.payload, session }));
        const job = coalescer.submit(body.kind, body.provider, body.model, items);
        await persist(job);
        return json(
          {
            route,
            jobId: job.id,
            state: job.state,
            sessions: job.sessions,
            items: job.items.length,
            expiresAt: job.expiresAt,
          },
          202,
        );
      }
      if (req.method === "POST" && url.pathname === "/batch/flush") {
        const flushed = await flushDue();
        return json({ flushed: flushed.map((j) => ({ jobId: j.id, state: j.state, providerJobId: j.providerJobId })) });
      }
      const retrieve = url.pathname.match(/^\/batch\/([^/]+)\/retrieve$/);
      if (req.method === "POST" && retrieve) {
        const job = coalescer.get(retrieve[1]) ?? (await load(retrieve[1]));
        if (!job) return json({ error: `unknown batch job ${retrieve[1]}` }, 404);
        if (job.state === "done" || job.state === "failed" || job.state === "expired") {
          return json({ jobId: job.id, state: job.state, results: job.results, error: job.error });
        }
        if (!job.providerJobId)
          return json({ jobId: job.id, state: job.state, note: "still accumulating; flush after the window closes" });
        const adapter = deps.adapters[job.provider];
        if (!adapter) return json({ error: `no batch adapter for provider ${job.provider}` }, 500);
        const out = await adapter.retrieve(job.providerJobId, await deps.keyFor(job.provider));
        if (out.done && out.results) {
          coalescer.complete(job.id, out.results);
        } else if (out.done && out.error) {
          coalescer.fail(job.id, out.error);
        }
        const fresh = coalescer.get(job.id) ?? job;
        await persist(fresh);
        return json({ jobId: fresh.id, state: fresh.state, results: fresh.results, error: fresh.error });
      }
      const get = url.pathname.match(/^\/batch\/([^/]+)$/);
      if (req.method === "GET" && get) {
        const job = coalescer.get(get[1]) ?? (await load(get[1]));
        if (!job) return json({ error: `unknown batch job ${get[1]}` }, 404);
        return json({
          jobId: job.id,
          state: job.state,
          sessions: job.sessions,
          items: job.items.length,
          results: job.results,
          error: job.error,
          expiresAt: job.expiresAt,
        });
      }
      return json(
        { error: "routes: POST /batch/submit, POST /batch/flush, GET /batch/:id, POST /batch/:id/retrieve" },
        404,
      );
    },
  };
}
