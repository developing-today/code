// Oracles for the batch layer: encouragement default, cross-session
// coalescing, idempotent resubmit, TTL expiry, submit->flush->retrieve.
import { test } from "node:test";
import assert from "node:assert/strict";
import { Coalescer, routeFor } from "../src/index.ts";
import { createBatchWorker } from "../src/worker.ts";
import { openAiCompatibleBatch, geminiBatch } from "../src/providers.ts";

test("route defaults to batch; sync only when latency-flagged", () => {
  assert.equal(routeFor({ kind: "enrich" }), "batch");
  assert.equal(routeFor({ kind: "decision" }), "batch");
  assert.equal(routeFor({ kind: "rerank" }), "batch");
  assert.equal(routeFor({ kind: "rerank", latencyCritical: true }), "sync");
});

test("submissions from different sessions coalesce into one job", () => {
  let now = 1_000;
  const c = new Coalescer({ windowMs: 60_000, now: () => now });
  const a = c.submit("decision", "gemini", "m", [{ id: "1", payload: { x: 1 }, session: "s1" }]);
  const b = c.submit("decision", "gemini", "m", [{ id: "2", payload: { x: 2 }, session: "s2" }]);
  assert.equal(a.id, b.id);
  assert.deepEqual(b.sessions.sort(), ["s1", "s2"]);
  assert.equal(b.items.length, 2);
  assert.equal(c.dueJobs().length, 0, "window still open");
  now += 61_000;
  const due = c.dueJobs();
  assert.equal(due.length, 1);
  assert.equal(due[0].state, "submitted");
  const next = c.submit("decision", "gemini", "m", [{ id: "3", payload: {}, session: "s3" }]);
  assert.notEqual(next.id, a.id, "later submit opens a fresh window");
});

test("idempotent resubmit returns the same job, no duplicate items", () => {
  const c = new Coalescer({ now: () => 5_000 });
  const items = [{ id: "1", payload: { x: 1 }, session: "s1" }];
  const a = c.submit("embed", "voyage", "m", items);
  const b = c.submit("embed", "voyage", "m", items);
  assert.equal(a.id, b.id);
  assert.equal(b.items.length, 1);
});

test("results expire after TTL", () => {
  let now = 0;
  const c = new Coalescer({ resultTtlMs: 1_000, now: () => now });
  const job = c.submit("enrich", "gemini", "m", [{ id: "1", payload: {}, session: "s" }]);
  c.complete(job.id, { "1": { topics: [] } });
  assert.equal(c.get(job.id)?.state, "done");
  now = 2_000;
  const expired = c.get(job.id);
  assert.equal(expired?.state, "expired");
  assert.equal(expired?.results, undefined);
});

test("worker submit -> flush -> retrieve round trip", async () => {
  const store = new Map<string, string>();
  let submittedItems = 0;
  const worker = createBatchWorker({
    store: { get: async (k) => store.get(k) ?? null, put: async (k, v) => void store.set(k, v) },
    adapters: {
      fake: {
        name: "fake",
        submit: async (job) => {
          submittedItems = job.items.length;
          return "provider-1";
        },
        retrieve: async () => ({ done: true, results: { "1": "a", "2": "b" } }),
      },
    },
    keyFor: async () => "key-by-name",
    coalescer: new Coalescer({ windowMs: 0 }),
  });
  const post = (path: string, body?: unknown) =>
    worker.fetch(new Request(`https://x${path}`, { method: "POST", body: body ? JSON.stringify(body) : undefined }));
  const s1: any = await (
    await post("/batch/submit", {
      kind: "decision",
      provider: "fake",
      model: "m",
      session: "s1",
      items: [{ id: "1", payload: {} }],
    })
  ).json();
  assert.equal(s1.route, "batch");
  const flushed: any = await (await post("/batch/flush")).json();
  assert.equal(flushed.flushed[0].state, "running");
  assert.equal(submittedItems, 1);
  const got: any = await (await post(`/batch/${s1.jobId}/retrieve`)).json();
  assert.equal(got.state, "done");
  assert.deepEqual(got.results, { "1": "a", "2": "b" });
  const sync = await post("/batch/submit", {
    kind: "rerank",
    provider: "fake",
    model: "m",
    latencyCritical: true,
    items: [{ id: "9", payload: {} }],
  });
  assert.equal(sync.status, 409, "latency-flagged work is refused by the batch route");
});

test("openai-compatible adapter submits JSONL and retrieves by custom_id", async () => {
  const calls: string[] = [];
  const fakeFetch = async (url: string) => {
    calls.push(url);
    if (url.endsWith("/v1/files")) return Response.json({ id: "file-1" });
    if (url.endsWith("/v1/batches")) return Response.json({ id: "batch-1" });
    if (url.includes("/v1/batches/")) return Response.json({ status: "completed", output_file_id: "out-1" });
    return new Response(JSON.stringify({ custom_id: "1", response: { body: { ok: true } } }) + "\n");
  };
  const adapter = openAiCompatibleBatch("fake", "https://api.example", fakeFetch as any);
  const job: any = { id: "j", model: "m", items: [{ id: "1", payload: { model: "m" }, session: "s" }] };
  assert.equal(await adapter.submit(job, "k"), "batch-1");
  const out = await adapter.retrieve("batch-1", "k");
  assert.deepEqual(out.results, { "1": { ok: true } });
  assert.equal(calls.length, 4);
});

test("gemini adapter submits inline batch and retrieves keyed results", async () => {
  const fakeFetch = async (url: string, init?: any) => {
    if (url.includes("batchGenerateContent")) {
      const body = JSON.parse(init.body);
      assert.equal(body.batch.input_config.requests.requests[0].metadata.key, "1");
      return Response.json({ name: "batches/123" });
    }
    return Response.json({
      done: true,
      response: { inlinedResponses: { inlinedResponses: [{ metadata: { key: "1" }, response: { text: "hi" } }] } },
    });
  };
  const adapter = geminiBatch(fakeFetch as any);
  const job: any = { id: "j", model: "gemini-x", items: [{ id: "1", payload: { contents: [] }, session: "s" }] };
  assert.equal(await adapter.submit(job, "k"), "batches/123");
  const out = await adapter.retrieve("batches/123", "k");
  assert.deepEqual(out.results, { "1": { text: "hi" } });
});
