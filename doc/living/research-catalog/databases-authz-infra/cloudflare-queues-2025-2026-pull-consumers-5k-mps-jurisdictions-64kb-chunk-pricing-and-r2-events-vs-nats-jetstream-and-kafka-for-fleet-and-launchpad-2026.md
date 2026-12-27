# Cloudflare Queues (2025–2026): 5,000 msg/s HTTP Pull Consumers, `eu`/`us`/`fedramp` Jurisdictions, 64 KB Chunk Pricing, R2 Event Notifications & Trade-offs vs. NATS JetStream and Kafka

- **Slug:** `cloudflare-queues-2025-2026-pull-consumers-5k-mps-jurisdictions-64kb-chunk-pricing-and-r2-events-vs-nats-jetstream-and-kafka-for-fleet-and-launchpad-2026`
- **Category / Lane:** `databases-authz-infra` (Research Library Lane 4)
- **Status:** `researched`
- **Last Researched (UTC):** `2026-12-27`
- **Next Refresh Target:** `2027-06-27` (or upon native multi-consumer fan-out / FIFO / >128 KB payload updates)
- **Primary Docs:** [Cloudflare Queues Docs](https://developers.cloudflare.com/queues/reference/how-queues-works/), [Changelog](https://developers.cloudflare.com/queues/platform/changelog/), [Limits](https://developers.cloudflare.com/queues/platform/limits/), [Pricing](https://developers.cloudflare.com/queues/platform/pricing/)
- **Tracking Epic:** `Refs #20785`

## 1. Executive Summary

**Cloudflare Queues** is Cloudflare's serverless, globally managed, **zero-egress** asynchronous message queue built natively into the Workers runtime and accessible externally over HTTP via **Pull Consumers**. Between late 2024 and late 2026, Queues evolved from a Workers-only helper into a production-viable edge-to-origin job bus: throughput reached **5,000 messages/second per queue** for both push Workers (up to **250 concurrent consumer invocations**, **15-minute wall time**, up to **5 minutes CPU time**) and HTTP pull consumers (upgraded April 17, 2025 from 1,200 requests/5 minutes account-wide), retention became configurable from **60 seconds to 14 days**, **Pause & Purge** landed for backlog operations, a **Free tier** launched in January 2026 (10,000 ops/day, 24-hour retention), and **immutable data location jurisdictions** (`eu`, `us`, `fedramp`) shipped in September 2026.

Its core architectural trade-offs are sharp and non-negotiable: **single active consumer per queue** (no native multi-subscriber fan-out or consumer groups on one queue), **at-least-once delivery without strict global FIFO**, **128 KB max message size** billed in **64 KB operation chunks** (3 operations per delivered message under 64 KB = write + read + delete), and an **empty-poll billing trap** on HTTP pull consumers. For `developing-today/code`, Cloudflare Queues is an ideal **edge-to-homelab / edge-to-Talos ingress buffer** (especially paired with **R2 Event Notifications** and **Cloudflare Workflows** for `launchpad` and `fleet`), while **NATS JetStream** or **Apache Kafka 4.x** remains necessary for low-latency internal pub/sub, multi-consumer fan-out, and strict ordered log replay inside Talos clusters.

## 2. Architecture & Delivery Semantics

Cloudflare Queues decouples producers (Workers bindings, Durable Objects, R2 Event Notifications, Event Subscriptions, or HTTP producers) from two mutually exclusive consumer models per queue:

1. **Push Consumer (Cloudflare Worker):** The queue invokes a bound Worker's `queue(batch, env)` handler whenever either `max_batch_size` (default `10`, max `100`) or `max_batch_timeout` (default `5 s`, max `60 s`) is reached. Empty queues trigger **zero** Worker invocations and **zero** read operations. Concurrency autoscales up to **250 concurrent invocations** per queue, and explicit `.retry()` / `.retryAll()` calls no longer penalize concurrency autoscaling.
2. **HTTP Pull Consumer (External Infrastructure):** Any external HTTP client (e.g., Rust workers on Talos Linux, homelab GPU nodes, or GCP Cloud Run worker pools) calls `POST .../pull` with optional `batch_size` and `visibility_timeout` (default `30 s`, max **12 hours**) to lease messages, then `POST .../ack` with each `lease_id` to acknowledge or explicitly retry. Authentication uses a Cloudflare API Token scoped to `queues_read` + `queues_write` (both required because consuming mutates queue state). Enabling HTTP pull via `wrangler.toml`/`wrangler.jsonc` is no longer supported; it must be configured via `wrangler` CLI or the dashboard.

**Key delivery invariants:**

- **Single active consumer per queue:** Each queue supports only one active consumer (push Worker or HTTP pull). Fan-out to multiple independent downstream services requires writing to multiple queues or routing through a dispatcher Worker / [Cloudflare Workflows](./cloudflare-workflows-ga-2025-2026-step-durability-waitforevent-streamed-outputs-and-event-subscriptions-vs-temporal-restate-and-dbos-for-launchpad-and-fleet-2026.md).
- **At-least-once delivery & partial batch acknowledgment:** By default, batches are all-or-nothing—an uncaught error on message 10 redelivers messages 1–10. Consumers must call per-message `.ack()` / `.retry({ delaySeconds })` (or send partial `/ack` arrays on pull consumers) to avoid duplicate work.
- **Dead Letter Queues (DLQs):** Messages exhausting `max_retries` (default `3`) route to a named `dead_letter_queue`. Messages landing on a DLQ with no active consumer persist for **4 days** before automatic deletion.

## 3. 2025–2026 Evolution & Feature Timeline

- **Feb 14, 2025 — Configurable Retention:** Retention expanded from a fixed 4-day window to **60 seconds–14 days** (4 days default on Paid).
- **Mar 27, 2025 — Pause Delivery & Purge Queues:** Operators can pause consumer delivery while producers continue enqueueing, or purge a queue's backlog during incident recovery or misconfigured-producer rollbacks.
- **Apr 17, 2025 — Pull Consumer Throughput Breakthrough:** HTTP pull consumers jumped from a restrictive 1,200 requests/5 minutes account-wide cap to **5,000 messages/second per queue**, making external GPU/homelab/Kubernetes worker pools viable at production rates.
- **Jan 9, 2026 — Workers Free Tier Support:** Queues opened on the Workers Free plan with **10,000 operations/day**, up to **10,000 queues/account**, and a non-configurable **24-hour** retention window.
- **May 19, 2026 — Account-Level Budget Alerts:** Usage-based billing alerts integrated across Cloudflare account spend.
- **Sep 25, 2026 — Data Location Jurisdictions:** Added `eu` (European Union), `us` (United States), and `fedramp` (FedRAMP-Moderate data centers) jurisdiction pinning, set **immutably at queue creation**.
- **Late 2026 — Event Subscriptions & R2 Event Notifications:** Expanded structured event schemas ([Events & Schemas](https://developers.cloudflare.com/queues/event-subscriptions/events-schemas/)) for R2 object mutations and Cloudflare platform events feeding directly into Queues.

## 4. Verified Limits & Pricing Model (Including Hidden Traps)

| Parameter                     | Workers Free                       | Workers Paid                                     | Notes                                                                  |
| :---------------------------- | :--------------------------------- | :----------------------------------------------- | :--------------------------------------------------------------------- |
| **Included Operations**       | `10,000` ops/day                   | `1,000,000` ops/month                            | Paid overage: **\$0.40 / million operations**                          |
| **Data Egress / Bandwidth**   | \$0                                | \$0                                              | Zero egress fees, including HTTP pull to external clouds/homelab       |
| **Queues per Account**        | `10,000`                           | Unlimited (`10,000` included)                    | \$0.10 / month per queue above `10,000`                                |
| **Per-Queue Throughput**      | `5,000` msg/s                      | `5,000` msg/s                                    | Both push Workers and HTTP pull; `Too Many Requests` above limit       |
| **Max Message Size**          | `128 KB`                           | `128 KB`                                         | `1 KB = 1,000 bytes`; ~100 bytes internal metadata counts toward limit |
| **Max `sendBatch`**           | `100` msgs or `256 KB`             | `100` msgs or `256 KB`                           | Per producer call                                                      |
| **Max Consumer Batch / Wait** | `100` msgs / `60 s`                | `100` msgs / `60 s`                              | Default: `10` msgs / `5 s`                                             |
| **Consumer Wall / CPU Time**  | `15 min` wall / `30 s` default CPU | `15 min` wall / up to `5 min` (`300,000 ms`) CPU | Configurable via `limits.cpu_ms`                                       |
| **Pull `visibility_timeout`** | `30 s` default / `12 h` max        | `30 s` default / `12 h` max                      | Explicit `/ack` or `/retry` per `lease_id`                             |
| **Message Retention**         | `24 hours` (fixed)                 | `60 s`–`14 days` (`4 days` default)              | Expired messages deleted individually                                  |

**Verified pricing math & failure modes:**

1. **Per-message, per-64 KB chunk billing (not per batch):** Batching reduces _Worker invocations_, **not** Queues operation counts. Every standard message (`<= 64 KB`) incurs **3 operations** (1 write + 1 read + 1 delete).
   - _Worked example (1M `< 64 KB` msgs/day = 30M/month):_ `3 × 30M = 90M ops` -> `(90M - 1M) / 1M × \$0.40` = **\$35.60/month**.
   - _Worked example (100M `~127 KB` msgs/month):_ Each message counts as **two 64 KB chunks** (`2 × 3 × 100M = 600M ops`) -> **\$239.60/month**.
2. **Empty-queue pull consumer billing trap:** Unlike push Workers (which incur zero reads when idle), **HTTP pull consumers incur a billable read operation even when polling an empty queue**. External pull daemons must implement exponential backoff or jittered polling when queues are idle—a tight 100 ms poll loop across 50 pods would burn ~43M empty reads/day (~1.3B ops/month = ~\$519/month of pure waste).
3. **Retry & DLQ multiplication:** Every retry adds 1 read operation per message per 64 KB chunk; a message failing 3 retries and landing in a DLQ consumes **5 reads + DLQ write** before it is even processed.
4. **No hard spend cap & storage limits:** Exceeding per-queue storage returns `Storage Limit Exceeded` on `send()`/`sendBatch()`, and high-retry poison pills without a DLQ + backoff can spike operations quickly.

## 5. Comparison vs. NATS JetStream, Apache Kafka 4.x & Valkey Streams

| Dimension                       | Cloudflare Queues                                                 | NATS JetStream                                         | Apache Kafka 4.x (KRaft / Share Groups)                 | Valkey 9.2 Streams                                   |
| :------------------------------ | :---------------------------------------------------------------- | :----------------------------------------------------- | :------------------------------------------------------ | :--------------------------------------------------- |
| **Hosting & Ops**               | Fully managed serverless (Cloudflare)                             | Self-hosted on Talos / K8s or NGS                      | Self-hosted (Strimzi/Talos) or managed                  | Self-hosted on Talos / K8s                           |
| **Multi-Consumer Fan-Out**      | No (1 consumer per queue)                                         | Yes (durable/ephemeral consumers)                      | Yes (consumer groups + KIP-932 share groups)            | Yes (`XREADGROUP`)                                   |
| **Ordering Guarantee**          | Best-effort, at-least-once                                        | Per-stream strict order                                | Per-partition strict order                              | Per-stream strict order                              |
| **Max Payload**                 | `128 KB` (`64 KB` billing chunks)                                 | Configurable (default `1 MB`–`64 MB`)                  | Configurable (default `1 MB`+)                          | Memory-bounded                                       |
| **External Pull / Zero Egress** | Native HTTPS pull (`5k` msg/s, \$0 egress, `12 h` lease)          | Requires tunnel/mTLS/Leaf Nodes                        | Requires public/VPN broker exposure                     | Internal cluster only                                |
| **Ideal Role in Our Stack**     | Edge-to-origin ingress, R2 event triggers, bursty serverless jobs | Primary internal `fleet`/`id` messaging & KV/JetStream | High-throughput analytics/event log & Iceberg pipelines | Ultra-low-latency ephemeral in-cluster state/streams |

## 6. Cross-Platform, Wasm & Standards Implications

- **Zero-dependency HTTP / Wasm interoperability:** Because producers and pull consumers speak plain HTTPS + JSON (`application/json` default since March 2024), any **Rust (`reqwest`/`hyper`), Zig, Roc, Android, or WASI HTTP** client can enqueue or pull jobs without proprietary binary wire protocols or broker SDKs.
- **No AMQP/MQTT/Kafka wire compatibility:** Queues is strictly Cloudflare's proprietary Workers binding + REST API. Migrating off requires abstracting behind a thin `QueueProducer`/`QueueConsumer` trait in Rust (`fleet`/`launchpad`).
- **Jurisdictional compliance (`eu`/`us`/`fedramp`):** Because jurisdiction is immutable at creation time, multi-region compliance for `id` or `launchpad` requires naming queues per jurisdiction (e.g., `launchpad-ingest-us`, `launchpad-ingest-eu`) and routing at the edge Worker.

## 7. Concrete Relevance to `developing-today/code`

1. **R2 Nix Binary Cache & `launchpad` Asset Ingestion:** Wire **R2 Event Notifications** into Cloudflare Queues to trigger asynchronous post-upload indexing, SBOM/checksum verification, or [Cloudflare Basin / Pipelines](./cloudflare-basin-pipelines-ga-iceberg-sinks-and-cf-cli-cloudflare-config-ts-2026.md) metadata compaction without blocking uploads.
2. **Edge-to-Homelab / Talos GPU & Build Workers via HTTP Pull:** Instead of exposing inbound webhooks into the homelab or Talos cluster, `launchpad` / `fleet` edge Workers can enqueue heavy jobs (e.g., ComfyUI GPU renders, Nix builds, or batch indexing) into a Queue while homelab Rust daemons **pull outbound over HTTPS** with a `visibility_timeout` up to 12 hours and **\$0 egress**—pair with adaptive backoff (e.g., 1 s -> 30 s when empty) to avoid the empty-poll read trap.
3. **Keep Payloads `< 64 KB` (Claim-Check Pattern):** Store large blobs in R2 and pass only compact `< 4 KB` JSON pointers (R2 key, SHA-256, tenant ID) through Queues to stay in the 1x 64 KB operation billing tier (3 ops/message instead of 6).
4. **Do Not Use Queues for Internal `fleet` Fan-Out or Ordered Event Sourcing:** Use [NATS JetStream / Kafka 4.x](./apache-kafka-40-to-44-2025-2026-kraft-only-kip932-share-groups-kip1150-diskless-vs-redpanda-2622-automq-174-and-nats-jetstream-for-fleet-talos-and-r2-2026.md) or [Durable Objects SQLite](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md) when strict ordering, multi-consumer fan-out, or stateful actor coordination is required.

## 8. Related Catalog Articles & Newly Queued Topics

### Cross-Linked Catalog Articles

- [Cloudflare Workflows GA: Step Durability, `waitForEvent` & Event Subscriptions vs. Temporal/Restate](./cloudflare-workflows-ga-2025-2026-step-durability-waitforevent-streamed-outputs-and-event-subscriptions-vs-temporal-restate-and-dbos-for-launchpad-and-fleet-2026.md)
- [Cloudflare Basin & Pipelines GA: Iceberg Sinks & `cloudflare-config.ts`](./cloudflare-basin-pipelines-ga-iceberg-sinks-and-cf-cli-cloudflare-config-ts-2026.md)
- [Cloudflare Durable Objects SQLite & R2 Iceberg](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
- [Cloudflare Containers, Sandboxes 1.0 & Workers VPC Mesh Networks](./cloudflare-containers-durable-object-api-sandboxes-10-and-workers-vpc-mesh-networks-for-fleet-and-homelab-2026.md)
- [Apache Kafka 4.0–4.4 (KRaft, KIP-932 Share Groups, KIP-1150 Diskless) vs. Redpanda, AutoMQ & NATS JetStream](./apache-kafka-40-to-44-2025-2026-kraft-only-kip932-share-groups-kip1150-diskless-vs-redpanda-2622-automq-174-and-nats-jetstream-for-fleet-talos-and-r2-2026.md)
- [Valkey 9.2 Forkless Cache & Streams vs. NATS JetStream & rqlite](./valkey-92-forkless-cache-and-streams-vs-nats-jetstream-and-rqlite-for-id-fleet-and-super-2026.md)

### Newly Queued Follow-Up Topics

- **Google Cloud Firestore Enterprise Edition (MongoDB Compatibility, Size-Based Units & Spanner-Backed Storage, 2025–2026):** Deep-dive on Firestore Enterprise's 4 KiB read / 1 KiB write unit billing vs. Firestore Standard, DynamoDB, and Cloud Spanner.
- **Apache Cassandra 5.1 & Accord (CEP-15) Leaderless Multi-Partition Transactions + TCM (CEP-21):** Evaluating Accord vs. CockroachDB, Spanner, and ScyllaDB Tablets.
- **Cloudflare Queues Pull-Consumer Backoff & Claim-Check Rust Client (`fleet-queue-pull`):** Design pattern for adaptive-backoff HTTP pull workers on Talos/homelab with R2 claim-check payloads and DLQ alerting.

## 9. Primary Sources & Citations

1. [Cloudflare Queues — How Queues Works](https://developers.cloudflare.com/queues/reference/how-queues-works/) — Single consumer per queue, push vs. HTTP pull models, at-least-once delivery, all-or-nothing default batch retries.
2. [Cloudflare Queues — Changelog](https://developers.cloudflare.com/queues/platform/changelog/) & [Product Changelog Feed](https://developers.cloudflare.com/changelog/product/queues/) — `eu`/`us`/`fedramp` jurisdictions (Sep 25, 2026), Free tier 24h retention (Jan 9, 2026), 5,000 msg/s pull consumers (Apr 17, 2025), Pause & Purge (Mar 27, 2025), 60 s–14 d retention (Feb 14, 2025).
3. [Cloudflare Queues — Limits](https://developers.cloudflare.com/queues/platform/limits/) — 128 KB message size, 100-message / 256 KB `sendBatch`, 15-minute consumer wall time, up to 5-minute (`300,000 ms`) CPU time, 10,000 queues included.
4. [Cloudflare Queues — Pricing](https://developers.cloudflare.com/queues/platform/pricing/) — 64 KB chunk billing, 3 operations/message formula, \$0.40/million ops, zero egress fees, worked 30M & 100M monthly cost examples.
5. [Cloudflare Queues — Pull Consumers](https://developers.cloudflare.com/queues/configuration/pull-consumers/) — `visibility_timeout` (30 s default, 12 h max), `lease_id` `/ack` flow, `queues_read` + `queues_write` token permissions.
6. [Cloudflare Queues — Batching, Retries & Delays](https://developers.cloudflare.com/queues/configuration/batching-retries/) & [Dead Letter Queues](https://developers.cloudflare.com/queues/configuration/dead-letter-queues/) — Empty-queue pull read billing behavior, retry read charges, 4-day unconsumed DLQ retention.
7. [Cloudflare Queues — Events & Schemas](https://developers.cloudflare.com/queues/event-subscriptions/events-schemas/) — R2 Event Notifications and platform event subscriptions (Dec 2026).
