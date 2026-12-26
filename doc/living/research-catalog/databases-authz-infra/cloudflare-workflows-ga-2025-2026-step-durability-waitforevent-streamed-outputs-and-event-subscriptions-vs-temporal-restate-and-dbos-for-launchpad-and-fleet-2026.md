# Cloudflare Workflows GA (`2025`–`2026`): Step Durability, `waitForEvent`, Streamed Outputs & Event Subscriptions vs. Temporal, Restate & DBOS for `Launchpad` and `Fleet`

- **Status**: `r2` (Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [cloudflare-containers-ctx-container-durable-object-scheduling-snapshots-and-dec-2026-legacy-sunset-2026.md](./cloudflare-containers-ctx-container-durable-object-scheduling-snapshots-and-dec-2026-legacy-sunset-2026.md)
  - [cloudflare-dec-2026-workerd-s3-durable-objects-clustering-and-inbound-udp-workers-2026.md](./cloudflare-dec-2026-workerd-s3-durable-objects-clustering-and-inbound-udp-workers-2026.md)
  - [cloudflare-basin-pipelines-ga-iceberg-sinks-and-cf-cli-cloudflare-config-ts-2026.md](./cloudflare-basin-pipelines-ga-iceberg-sinks-and-cf-cli-cloudflare-config-ts-2026.md)
  - [cloudflare-workers-vpc-hyperdrive-and-d1-sessions-consistency-2026.md](./cloudflare-workers-vpc-hyperdrive-and-d1-sessions-consistency-2026.md)
  - [cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
  - [crossplane-v25-vs-opentofu-and-flux-for-fleet-talos-and-cloudflare-infra-2026.md](./crossplane-v25-vs-opentofu-and-flux-for-fleet-talos-and-cloudflare-infra-2026.md)

## 1. Architecture & 2025–2026 Milestones

**Cloudflare Workflows** is Cloudflare's serverless **step-based durable execution** engine built directly on the Workers (`workerd`) runtime ([Cloudflare Workflows GA Blog, Apr 7, 2025](https://blog.cloudflare.com/workflows-ga-production-ready-durable-execution/), [Workflows Release Notes](https://developers.cloudflare.com/workflows/reference/changelog/)). Instead of running a dedicated orchestrator cluster, developers express multi-step pipelines in standard TypeScript/JavaScript or Python using four primitives:

- **`step.do()`**: Executes an independently retriable code step and persists its serialized return value so crashes or hibernations resume without re-executing completed steps.
- **`step.sleep()` / `step.sleepUntil()`**: Pauses execution for minutes, hours, or days with **zero compute billing while waiting**.
- **`step.waitForEvent()`**: Suspends execution until an external webhook, human approval, or R2 event notification arrives via `instance.sendEvent({ type, payload })`, supporting `Promise.race(...)` across competing event types and timeouts.

Key verified releases from GA (April 2025) through 2026 ([Workflows Release Notes](https://developers.cloudflare.com/workflows/reference/changelog/), [Event Subscriptions](https://developers.cloudflare.com/workflows/reference/event-subscriptions/), [Python Bindings](https://developers.cloudflare.com/workflows/python/bindings/)):

- **Concurrency Expansion (Feb–Apr 2025)**: Raised concurrent running Workflow instances from `100` to **`4,500`**, added `waitForEvent`, CPU-time observability metrics, and `vitest` integration (`cloudflare:test`, expanded Sep 12, 2025).
- **Python Workflows Open Beta (Aug 22, 2025)**: Enabled Python `WorkflowEntrypoint` classes (`python_workflows` + `python_workers` compatibility flags, `compatibility_date >= 2025-08-01`) with `create()`, `create_batch()`, `pause()`, `resume()`, `restart()`, `terminate()`, and `send_event()` over Workers FFI.
- **Streamed Step Outputs (Mar 26, 2026)**: JavaScript `step.do()` steps can now return `ReadableStream<Uint8Array>`, persisting large binary outputs without hitting the **1 MiB non-stream step-result limit** (still counted against overall Workflow instance storage).
- **Full Local Lifecycle CLI (Mar 23 – Apr 1, 2026)**: Added local `pause()`, `resume()`, `restart()`, and `terminate()` in `wrangler dev` and `--local` support across all `wrangler workflows` CLI commands.
- **Event Subscriptions (Apr 2026)**: Publishes structured lifecycle events (`cf.workflows.workflow.instance.{queued,started,paused,errored,completed}`) directly to Cloudflare Queues for downstream Workers or HTTP pull consumers.

## 2. Pricing, Limits, Design Trade-Offs & Failure Modes

- **Published Pricing Model** ([Cloudflare Workflows GA Blog](https://blog.cloudflare.com/workflows-ga-production-ready-durable-execution/)):
  - **Workers Free**: `10 ms` CPU time per Workflow, `100,000` invocations/day (shared with Workers), `1 GB` storage.
  - **Workers Paid**: `30M` CPU-ms/month included (`+$0.02` per additional million CPU-ms), `10M` requests/month (`+$0.30` per additional million), `1 GB` storage included (`+$0.20/GB-month`, billed starting Sep 15, 2025). No charge while sleeping or waiting for events.
- **Idempotency & Non-Determinism Failure Modes**:
  - Durable execution guarantees step persistence, **not** automatic side-effect idempotency—every external API call, payment charge, or database write inside `step.do()` must still use idempotency keys because a crash after the external call but before step commit will retry the step ([WorkflowBuilder 2026 Field Notes](https://www.workflowbuilder.io/blog/reliability-is-the-new-model-selection), [Zylos Durable Execution Research, Feb 2026](https://zylos.ai/research/2026-02-17-durable-execution-ai-agents/)).
  - Non-deterministic logic (LLM calls, random IDs, timestamps) must live inside `step.do()` rather than bare top-level workflow code so replays remain consistent.
- **Scale & Portability Constraints**:
  - The `4,500` concurrent running instance limit and `1 MiB` non-stream step-result cap (mitigated for binary payloads by `ReadableStream<Uint8Array>`) require careful fan-out throttling and storing large JSON/blobs in R2 (passing only R2 keys between steps).
  - Workflows is tightly coupled to Cloudflare's control plane—migrating an active multi-week workflow fleet off Cloudflare requires re-implementing against a portable engine.

## 3. Comparison Matrix: Cloudflare Workflows vs. Temporal, Restate & DBOS

| Engine                        | Execution Model                           | Infrastructure Footprint                                          | Best Fit in `developing-today/code`                                                                                             |
| ----------------------------- | ----------------------------------------- | ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| **Cloudflare Workflows (GA)** | Step-based durable execution on `workerd` | Zero ops (managed on Cloudflare Workers)                          | `Launchpad` edge webhooks, R2/D1 pipelines, human-in-the-loop approvals, and lightweight async jobs                             |
| **Restate**                   | Lightweight Rust journal-based replay     | Single binary / small K8s deployment or Restate Cloud             | Self-hosted `Fleet` / homelab services on Talos Kubernetes needing portable durable execution without Temporal's cluster weight |
| **Temporal**                  | Enterprise journal-based replay           | Heavyweight cluster (frontend, history, matching, persistence DB) | Large multi-service `Super` orchestration or multi-month agent workflows with strict compliance/tooling needs                   |
| **DBOS**                      | Postgres-backed durable execution         | Zero extra infra beyond existing PostgreSQL                       | `Fleet` / `Super` services already running `CloudNativePG` (PostgreSQL 18/19) that want transactional workflow durability in-DB |

## 4. Cross-Platform, Wasm & Android Implications

- **Wasm / Edge**: Cloudflare Workflows runs natively on V8 isolates (`workerd`) alongside `workers-rs` / TypeScript Workers and Python Workers (via Pyodide/FFI). It is not a client-side browser/Android runtime; Android apps (`id` / `Launchpad`) interact with Workflows over HTTPS/webhooks or by pushing state through `sendEvent()` and reading status/results from D1/R2/Durable Objects.

## 5. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: GA date (Apr 7, 2025), 4,500 concurrent instance limit, `waitForEvent` + `Promise.race`, GA pricing table, Python Workflows beta (Aug 22, 2025), `cloudflare:test` Vitest support (Sep 12, 2025), `ReadableStream<Uint8Array>` streamed step outputs bypassing the 1 MiB non-stream limit (Mar 26, 2026), `--local` Wrangler CLI lifecycle support (Apr 1, 2026), and Queue Event Subscriptions (`cf.workflows.workflow.instance.*`) are verified directly from official Cloudflare docs and blog posts.
- **Third-Party Synthesis**: Comparative positioning against Temporal, Restate, Hatchet, and DBOS is synthesized from [Zylos Durable Execution Research (Feb 2026)](https://zylos.ai/research/2026-02-17-durable-execution-ai-agents/) and [WorkflowBuilder (Jun 2026)](https://www.workflowbuilder.io/blog/reliability-is-the-new-model-selection).
- **Speculation / Forward-Looking**: Future concurrency increases beyond 4,500 and Python Workflows GA date are not yet fixed in public release notes; verify live limits in `developers.cloudflare.com/workflows/reference/limits/` before high-fan-out launches.

## 6. Concrete Relevance & Recommendations for `Launchpad` and `Fleet`

1. **Use Cloudflare Workflows for `Launchpad` Edge Orchestration**:
   - Offload multi-step onboarding, R2 upload post-processing, webhook retries, and human-in-the-loop approvals to Cloudflare Workflows (passing R2 keys rather than large inline JSON between steps, and subscribing to `cf.workflows.workflow.instance.errored` on a Cloudflare Queue for dead-letter alerting).
2. **Use DBOS or Restate (Not Temporal) for Self-Hosted `Fleet` / Homelab Durability**:
   - On Talos Kubernetes (`CloudNativePG` + PostgreSQL 19), start with **DBOS** (zero extra stateful cluster) for Postgres-centric durable jobs, or **Restate** (lightweight Rust server) when cross-service RPC durability is needed without Temporal's operational weight.
3. **Mandate Idempotency Keys & Local `cloudflare:test` Suites**:
   - Require every `step.do()` calling an external API or mutating D1/Postgres to carry a deterministic idempotency key derived from `event.instanceId + stepName`, and test retry/timeout paths in CI using `cloudflare:test` + `wrangler workflows --local`.

## 7. Primary Citations

- [Cloudflare Blog: Cloudflare Workflows is now GA (Apr 7, 2025)](https://blog.cloudflare.com/workflows-ga-production-ready-durable-execution/)
- [Cloudflare Workflows Release Notes / Changelog (through Apr 2026)](https://developers.cloudflare.com/workflows/reference/changelog/)
- [Cloudflare Workflows Event Subscriptions Docs (Apr 22, 2026)](https://developers.cloudflare.com/workflows/reference/event-subscriptions/)
- [Cloudflare Workflows Python Bindings & Interaction Docs (Sep 17, 2026)](https://developers.cloudflare.com/workflows/python/bindings/)
- [Zylos Research: Durable Execution Patterns for AI Agents (Feb 17, 2026)](https://zylos.ai/research/2026-02-17-durable-execution-ai-agents/)
- [WorkflowBuilder: Production Reliability & Idempotency Trade-offs (Jun 22, 2026)](https://www.workflowbuilder.io/blog/reliability-is-the-new-model-selection)
