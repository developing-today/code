# ai-batch — batch-first AI jobs

Drew's directive (2027-01-02): enable and encourage batching, submit/retrieve
to encourage it further, batch across sessions when possible.

- **Batch is the default route.** `routeFor()` sends everything to batch
  unless the caller explicitly flags `latencyCritical` (a human waiting on
  that exact answer). Enrichment, tagging, decision sweeps and backfill
  never flag latency.
- **Submit returns immediately.** `POST /batch/submit` coalesces items from
  any session into one provider batch per (kind, provider, model) over an
  accumulation window (default 60s / 500 items). `POST /batch/flush`
  submits due jobs; `POST /batch/:id/retrieve` polls and stores results;
  `GET /batch/:id` reads state.
- **Provider batches, not per-request calls.** OpenAI, Mistral and Groq
  batch APIs run at 50% of synchronous list; Gemini batch is likewise
  discounted. Adapters in `src/providers.ts`, fetch injected.
- **Idempotency keys** hash kind/provider/model/items, so resubmitting the
  same work returns the same job instead of paying twice.
- **Result TTL** (default 7 days) bounds stored payloads; expired results
  are dropped, job state remains readable.

The AI router Worker mounts `createBatchWorker` beside its synchronous
rerank/embed/decision routes; the Atlas enrichment runner uses the same
submit/retrieve shape against the Gemini batch API
(`pkgs/atlas-search/tools/enrich_batch.py --mode batch`, the default).

Tests: `node --test "test/*.test.ts"` — encouragement default, cross-session
coalescing, idempotent resubmit, TTL expiry, submit→flush→retrieve, and both
provider adapter shapes against fake fetch.
