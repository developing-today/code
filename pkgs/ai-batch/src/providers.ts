// Provider batch adapters: submit a coalesced job, retrieve later.
// Batch pricing is the point: OpenAI, Mistral and Groq batch APIs run
// at 50% of synchronous list; Gemini batch is likewise discounted.
// Fetch is injected so tests never touch the network and the Worker
// supplies its own. API keys arrive by name from the caller; nothing
// here reads environment or stores secrets.

import type { BatchJob } from "./index.ts";

export type FetchFn = (url: string, init?: RequestInit) => Promise<Response>;

export interface ProviderAdapter {
  name: string;
  /** Submit the whole coalesced job; returns the provider's job id. */
  submit(job: BatchJob, apiKey: string): Promise<string>;
  /** Poll once. done=false means keep waiting; results keyed by item id. */
  retrieve(
    providerJobId: string,
    apiKey: string,
  ): Promise<{ done: boolean; results?: Record<string, unknown>; error?: string }>;
}

async function jsonOrThrow(resp: Response, what: string): Promise<any> {
  const body: any = await resp.json().catch(() => ({}));
  if (!resp.ok) throw new Error(`${what} failed: HTTP ${resp.status} ${JSON.stringify(body).slice(0, 300)}`);
  return body;
}

/**
 * OpenAI-compatible batch shape (OpenAI, Mistral, Groq): upload a
 * JSONL file of requests, create a batch over it, poll, download the
 * output file. One provider batch carries every coalesced session.
 */
export function openAiCompatibleBatch(name: string, baseUrl: string, fetchFn: FetchFn = fetch): ProviderAdapter {
  const auth = (apiKey: string) => ({ Authorization: `Bearer ${apiKey}` });
  return {
    name,
    async submit(job, apiKey) {
      const lines = job.items.map((item) =>
        JSON.stringify({ custom_id: item.id, method: "POST", url: "/v1/chat/completions", body: item.payload }),
      );
      const form = new FormData();
      form.append("purpose", "batch");
      form.append("file", new Blob([lines.join("\n") + "\n"], { type: "application/jsonl" }), "batch.jsonl");
      const file = await jsonOrThrow(
        await fetchFn(`${baseUrl}/v1/files`, { method: "POST", headers: auth(apiKey), body: form }),
        `${name} batch file upload`,
      );
      const batch = await jsonOrThrow(
        await fetchFn(`${baseUrl}/v1/batches`, {
          method: "POST",
          headers: { ...auth(apiKey), "Content-Type": "application/json" },
          body: JSON.stringify({ input_file_id: file.id, endpoint: "/v1/chat/completions", completion_window: "24h" }),
        }),
        `${name} batch create`,
      );
      return batch.id;
    },
    async retrieve(providerJobId, apiKey) {
      const batch = await jsonOrThrow(
        await fetchFn(`${baseUrl}/v1/batches/${providerJobId}`, { headers: auth(apiKey) }),
        `${name} batch retrieve`,
      );
      if (batch.status === "failed" || batch.status === "expired" || batch.status === "cancelled") {
        return { done: true, error: `${name} batch ${batch.status}` };
      }
      if (batch.status !== "completed" || !batch.output_file_id) return { done: false };
      const resp = await fetchFn(`${baseUrl}/v1/files/${batch.output_file_id}/content`, { headers: auth(apiKey) });
      if (!resp.ok) throw new Error(`${name} batch output download failed: HTTP ${resp.status}`);
      const results: Record<string, unknown> = {};
      for (const line of (await resp.text()).split("\n")) {
        if (!line.trim()) continue;
        const row = JSON.parse(line);
        results[row.custom_id] = row.response?.body ?? row.error ?? row;
      }
      return { done: true, results };
    },
  };
}

export const openAiBatch = (fetchFn?: FetchFn) => openAiCompatibleBatch("openai", "https://api.openai.com", fetchFn);
export const groqBatch = (fetchFn?: FetchFn) => openAiCompatibleBatch("groq", "https://api.groq.com/openai", fetchFn);

/** Mistral batch: same JSONL upload, but jobs live at /v1/batch/jobs
 * with input_files + model, and status SUCCESS carries output_file. */
export function mistralBatch(fetchFn: FetchFn = fetch): ProviderAdapter {
  const base = "https://api.mistral.ai";
  const auth = (apiKey: string) => ({ Authorization: `Bearer ${apiKey}` });
  return {
    name: "mistral",
    async submit(job, apiKey) {
      const lines = job.items.map((item) => JSON.stringify({ custom_id: item.id, body: item.payload }));
      const form = new FormData();
      form.append("purpose", "batch");
      form.append("file", new Blob([lines.join("\n") + "\n"], { type: "application/jsonl" }), "batch.jsonl");
      const file = await jsonOrThrow(
        await fetchFn(`${base}/v1/files`, { method: "POST", headers: auth(apiKey), body: form }),
        "mistral batch file upload",
      );
      const batch = await jsonOrThrow(
        await fetchFn(`${base}/v1/batch/jobs`, {
          method: "POST",
          headers: { ...auth(apiKey), "Content-Type": "application/json" },
          body: JSON.stringify({ input_files: [file.id], model: job.model, endpoint: "/v1/chat/completions" }),
        }),
        "mistral batch create",
      );
      return batch.id;
    },
    async retrieve(providerJobId, apiKey) {
      const batch = await jsonOrThrow(
        await fetchFn(`${base}/v1/batch/jobs/${providerJobId}`, { headers: auth(apiKey) }),
        "mistral batch retrieve",
      );
      if (batch.status === "FAILED" || batch.status === "TIMEOUT_EXCEEDED" || batch.status === "CANCELLED") {
        return { done: true, error: `mistral batch ${batch.status}` };
      }
      if (batch.status !== "SUCCESS" || !batch.output_file) return { done: false };
      const resp = await fetchFn(`${base}/v1/files/${batch.output_file}/content`, { headers: auth(apiKey) });
      if (!resp.ok) throw new Error(`mistral batch output download failed: HTTP ${resp.status}`);
      const results: Record<string, unknown> = {};
      for (const line of (await resp.text()).split("\n")) {
        if (!line.trim()) continue;
        const row = JSON.parse(line);
        results[row.custom_id] = row.response?.body ?? row.error ?? row;
      }
      return { done: true, results };
    },
  };
}

/**
 * Workers AI has no provider batch API; the batch win there is the
 * coalescing itself — one run call carrying every session's items as
 * an array input (embed/rerank models accept arrays), inside the
 * daily free Neuron allocation. Submit starts the run and returns a
 * local job id; retrieve awaits it. In the deployed Worker the
 * promise lives in the Durable Object / KV-backed job record.
 */
export function workersAiBatch(accountId: string, fetchFn: FetchFn = fetch): ProviderAdapter {
  const pending = new Map<string, Promise<Record<string, unknown>>>();
  return {
    name: "workers-ai",
    async submit(job, apiKey) {
      const id = `workers-ai-${job.id}`;
      const texts = job.items.map((i) => (i.payload as any)?.text ?? "");
      const run = (async () => {
        const body = await jsonOrThrow(
          await fetchFn(`https://api.cloudflare.com/client/v4/accounts/${accountId}/ai/run/${job.model}`, {
            method: "POST",
            headers: { Authorization: `Bearer ${apiKey}`, "Content-Type": "application/json" },
            body: JSON.stringify({ text: texts }),
          }),
          "workers-ai batch run",
        );
        const data = body.result?.data ?? [];
        const results: Record<string, unknown> = {};
        job.items.forEach((item, idx) => {
          results[item.id] = data[idx] ?? null;
        });
        return results;
      })();
      pending.set(id, run);
      return id;
    },
    async retrieve(providerJobId) {
      const run = pending.get(providerJobId);
      if (!run) return { done: true, error: `unknown workers-ai job ${providerJobId}` };
      try {
        return { done: true, results: await run };
      } catch (err) {
        return { done: true, error: err instanceof Error ? err.message : String(err) };
      }
    },
  };
}

/**
 * Gemini batch: inline requests to batchGenerateContent, poll the
 * long-running operation, read inlined responses keyed by item order.
 * Requires paid-tier billing on the key's project; free-tier keys
 * return 400 FAILED_PRECONDITION (verified live 2027-01-02).
 */
export function geminiBatch(fetchFn: FetchFn = fetch): ProviderAdapter {
  const base = "https://generativelanguage.googleapis.com/v1beta";
  return {
    name: "gemini",
    async submit(job, apiKey) {
      const body = {
        batch: {
          display_name: job.id,
          input_config: {
            requests: {
              requests: job.items.map((item) => ({ request: item.payload, metadata: { key: item.id } })),
            },
          },
        },
      };
      const op = await jsonOrThrow(
        await fetchFn(`${base}/models/${job.model}:batchGenerateContent`, {
          method: "POST",
          headers: { "x-goog-api-key": apiKey, "Content-Type": "application/json" },
          body: JSON.stringify(body),
        }),
        "gemini batch submit",
      );
      return op.name;
    },
    async retrieve(providerJobId, apiKey) {
      const op = await jsonOrThrow(
        await fetchFn(`${base}/${providerJobId}`, { headers: { "x-goog-api-key": apiKey } }),
        "gemini batch retrieve",
      );
      if (!op.done) return { done: false };
      if (op.error) return { done: true, error: `gemini batch failed: ${JSON.stringify(op.error).slice(0, 300)}` };
      const inlined = op.response?.inlinedResponses?.inlinedResponses ?? op.response?.inlinedResponses ?? [];
      const results: Record<string, unknown> = {};
      for (const row of inlined) {
        const key = row.metadata?.key;
        if (key) results[key] = row.response ?? row.error ?? row;
      }
      return { done: true, results };
    },
  };
}
