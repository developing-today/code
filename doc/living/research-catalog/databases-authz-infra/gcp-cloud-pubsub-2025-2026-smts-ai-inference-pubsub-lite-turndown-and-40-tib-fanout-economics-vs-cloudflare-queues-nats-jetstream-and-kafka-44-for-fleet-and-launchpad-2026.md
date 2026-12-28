# Google Cloud Pub/Sub (2025–2026): Single Message Transforms (JS UDFs & Vertex AI), Pub/Sub Lite Turndown, and $40/TiB Fan-Out Economics vs. Cloudflare Queues, NATS JetStream & Kafka 4.4 for `fleet` and `launchpad` (2026)

- **Catalog Lane**: Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Research Date**: 2026-12-27
- **Status**: Living Research Reference (`Refs #20785`)
- **Primary Targets**: `fleet` (GCP event ingestion, BigQuery/GCS sinks, GKE/Cloud Run decoupling), `launchpad` (Cloudflare Queues vs. GCP Pub/Sub boundary), homelab/Talos (`NATS JetStream` & `Kafka 4.x` self-hosted crossover)
- **Related Catalog Reports**:
  - [Apache Kafka 4.0–4.4 (KRaft-Only, KIP-932 Share Groups, KIP-1150 Diskless) vs. Redpanda, AutoMQ & NATS JetStream](./apache-kafka-40-to-44-2025-2026-kraft-only-kip932-share-groups-kip1150-diskless-vs-redpanda-2622-automq-174-and-nats-jetstream-for-fleet-talos-and-r2-2026.md)
  - [Cloudflare Queues (2025–2026): Pull Consumers, 5k mps, Jurisdictions & 64 KB Chunk Pricing vs. NATS & Kafka](./cloudflare-queues-2025-2026-pull-consumers-5k-mps-jurisdictions-64kb-chunk-pricing-and-r2-events-vs-nats-jetstream-and-kafka-for-fleet-and-launchpad-2026.md)
  - [GCP Cloud Run (2025–2026): Worker Pools GA, Blackwell GPUs & Direct VPC vs. Cloudflare Containers & Talos](./gcp-cloud-run-2025-2026-worker-pools-ga-blackwell-rtx-pro-6000-gpus-instances-direct-vpc-and-vs-cloudflare-containers-and-talos-k8s-for-fleet-and-launchpad-2026.md)
  - [GCP GKE 1.35–1.38 Autopilot, Custom ComputeClasses & Dataplane V2 vs. Talos & Cloud Run](./gcp-gke-135-to-138-autopilot-custom-computeclasses-dataplane-v2-image-streaming-and-pricing-2025-2026-vs-talos-linux-and-cloud-run-for-fleet-and-homelab-2026.md)
  - [GCP Spanner Late 2026: Default Isolation, Parameterized Views, Queues & Direct Connectivity](./gcp-spanner-late-2026-default-isolation-parameterized-views-queues-and-direct-connectivity-2026.md)
  - [Temporal v1.30 (2025–2026): Rust SDK GA, Worker Versioning & Cloud Run Serverless Workers vs. Restate & Cloudflare Workflows](./temporal-v130-2025-2026-mit-durable-execution-rust-sdk-ga-worker-versioning-ga-nexus-ga-and-cloud-run-serverless-workers-vs-restate-and-cloudflare-workflows-for-fleet-and-launchpad-2026.md)

## 1. Executive Summary & Architectural Decision Matrix

In 2025–2026, **Google Cloud Pub/Sub** consolidated GCP's managed messaging story around two major shifts: (1) adding inline **Single Message Transforms (SMTs)**—both JavaScript UDFs and direct Vertex AI inference—so teams can filter, strip PII, or enrich events before they hit storage or downstream sinks, and (2) **turning down Pub/Sub Lite** (new customers blocked Sep 24, 2024; inactive accounts cut Jul 15, 2025; final turndown extended from Mar 18, 2026 to **January 31, 2027**), steering partition-oriented, high-volume workloads toward **Google Cloud Managed Service for Apache Kafka** or self-hosted brokers.

At the same time, Pub/Sub's flat **$40/TiB** serverless meter hides three sharp cost multipliers (**publish + every subscription fan-out**, a **1,000-byte minimum message billing unit**, and **$50/TiB** with no free tier for BigQuery/Cloud Storage export and Kafka/Kinesis import subscriptions) that dictate a clear architectural boundary against **Cloudflare Queues**, **NATS JetStream**, and **Apache Kafka 4.x**:

| Dimension                               | Google Cloud Pub/Sub (2026)                                                                                                                              | Cloudflare Queues (2026)                                         | NATS JetStream (Talos / Homelab)                                    | Apache Kafka 4.4 / Managed Kafka                          |
| :-------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------- | :------------------------------------------------------------------ | :-------------------------------------------------------- |
| **Core Metering Model**                 | **10 GiB/mo free, then $40/TiB** (publish + every sub delivery); **1,000 B min/msg**; **$50/TiB** BQ/GCS/import subs; **~$0.27/GiB-mo** retention (>24h) | Operations + 64 KB chunk billing; zero R2/Workers egress         | Compute + LINSTOR/NVMe storage only (zero per-message tax)          | Managed Kafka compute/storage or self-hosted KRaft        |
| **Inline Transforms & Sinks**           | **JS UDF SMTs** ($40/TiB, `return null` drops pre-storage) + **Vertex AI SMTs** + native **BigQuery / GCS** subscriptions                                | Workers push/pull consumers + R2 event notifications             | Lightweight subjects/KV/streams (no built-in UDF/AI sink)           | Kafka Connect / Flink / Streams                           |
| **Delivery & Ordering**                 | At-least-once default; **Exactly-Once Delivery** (regional quota limits); optional ordering keys                                                         | At-least-once; pull & push consumers (5k mps/queue)              | At-least-once / exactly-once (dedup window)                         | Partition-ordered log; KIP-932 Share Groups               |
| **Fan-Out & Small-Msg Economics**       | **Expensive under high fan-out or tiny unbatched messages** (8x markup on 120 B msgs; 4 subs = 5x publish volume)                                        | Efficient for Workers-native queues; single-consumer-group focus | **Zero fan-out markup** (in-cluster multicast)                      | Zero fan-out markup (consumers read shared partition log) |
| **Best Fit in `developing-today/code`** | **GCP-native Cloud Run / GKE / BigQuery event glue** (low-to-moderate volume, GCP credits)                                                               | **`launchpad` Cloudflare Workers & R2 async pipelines**          | **`fleet` / homelab internal control plane & high-fan-out streams** | **High-throughput (>50 MB/s) partitioned event logs**     |

**Bottom-Line Recommendation**:

1. Use **Google Cloud Pub/Sub** specifically for **GCP-native integration glue** (Cloud Run Worker Pools, BigQuery/GCS archival, Vertex AI inline enrichment) where zero-ops scaling and Google AI Ultra GCP credits outweigh per-TiB metering—and **always batch small payloads (>1 KB)**, **attach server-side subscription filters**, and **prune unused subscriptions**.
2. Keep **`launchpad` edge queues** on **Cloudflare Queues** (avoiding cross-cloud GCP egress), and run **`fleet` / homelab high-fan-out or >50 MB/s sustained streams** on **NATS JetStream** or **Kafka 4.4** on Talos rather than paying Pub/Sub's $5,000–$7,500/month sustained throughput crossover.

## 2. 2025–2026 Feature Evolution: SMTs & Pub/Sub Lite Turndown

### 2.1 Single Message Transforms (JS UDFs & Vertex AI Inference)

Launched in mid-2025 and expanded through 2026 ([Google Cloud Pub/Sub SMTs & AI Inference Deep Dive, Apr 2026](https://medium.com/google-cloud/deep-dive-into-google-cloud-pub-sub-single-message-transforms-and-ai-inference-baa920d8103a), [Kamal Aboul-Hosn, Jun 2025](https://medium.com/@kamal.aboulhosn/cloud-pub-sub-udfs-github-terraform-99d62d900c00)), **Single Message Transforms (SMTs)** run inline on topics or subscriptions:

- **Topic-Level PII Stripping & Silent Drops (`javascriptUdf`)**: Deploying a JS UDF on a topic (`gcloud pubsub topics create ... --message-transforms-file=udf-smt.yaml`) lets functions mutate JSON fields (e.g., deleting PII before physical persistence) or **`return null` to drop invalid messages silently**. UDF processing is billed at **$40/TiB** processed natively.
- **Inline Vertex AI Inference (`aiInference`)**: Bypasses JavaScript entirely by binding a Vertex AI endpoint (e.g., `gemini-2.0-flash`) directly in YAML metadata, requiring `roles/aiplatform.user` on the Pub/Sub service agent (`service-<PROJECT_NUMBER>@gcp-sa-pubsub.iam.gserviceaccount.com`). Pub/Sub bills orchestration separately from Vertex AI token/inference charges.

### 2.2 Pub/Sub Lite Retirement Timeline

Google Cloud formally deprecated **Pub/Sub Lite** ([Pub/Sub Lite Docs](https://docs.cloud.google.com/pubsub/docs/pubsub-lite-documentation), [Pub/Sub Pricing](https://cloud.google.com/pubsub/pricing)):

- **Sep 24, 2024**: Closed to new customers.
- **Jul 15, 2025**: Access removed for accounts inactive during the prior 90-day window (Apr 15 – Jul 15, 2025).
- **2026 -> Jan 31, 2027 Final Turndown**: Google extended the final shutdown window beyond its earlier March 18, 2026 / June 30, 2026 dates to **January 31, 2027** across current documentation. Official migration targets are **Google Cloud Managed Service for Apache Kafka** (for partition-based, high-volume workloads) or standard **Cloud Pub/Sub** (for serverless fan-out). Do **not** build any new `fleet` or `atlas` pipeline on Pub/Sub Lite.

## 3. Quantitative Pricing Economics & Failure Modes (2026)

Verified against late-2026 pricing analyses ([C3X Pub/Sub Cost Breakdown, Sep 2026](https://c3x.dev/blog/gcp-pubsub-cost-explained/), [Airbyte 2026 Pricing Guide](https://airbyte.com/learn/google-pub-sub-pricing)):

| Cost Lever / Trap                      | Verified 2026 Mechanism                                                                                  | Concrete Numerical Impact                                                                                                                                                     |
| :------------------------------------- | :------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Fan-Out Multiplier**                 | Metered at **$40/TiB** on publish **and** on every delivery to every subscription (first 10 GiB/mo free) | 2 TiB/mo published -> **1 sub = ~$160/mo** (4 TiB); **3 subs = ~$320/mo** (8 TiB); **6 subs = ~$560/mo** (14 TiB); **10 TiB × 4 subs = ~$2,000/mo**.                          |
| **1,000-Byte Minimum Billing Unit**    | Every message < 1 KB is billed as 1,000 bytes                                                            | 500M × 120-byte messages (60 GB actual) bill as **500 GB (~8x markup)**; batching 10 records cuts this portion by **70–85%**.                                                 |
| **Export / Import Subscriptions**      | BigQuery, Cloud Storage, Kinesis, Kafka, Event Hubs, MSK, Confluent Cloud                                | **$50/TiB** with **no free tier** (plus separate BQ/GCS storage and query fees).                                                                                              |
| **Acknowledged Retention & Snapshots** | First 24 hours free; beyond 24h **~$0.27/GiB-month**                                                     | 2 TiB/mo topic: **7-day retention ≈ $127/mo** (~470 GiB) vs. **31-day max retention ≈ $553/mo** (~2 TiB).                                                                     |
| **Server-Side Subscription Filters**   | Filtered messages are not billed for delivery                                                            | Filtering out 90% of a stream server-side cuts that subscription's delivery bill by **~90%**.                                                                                 |
| **Sustained Throughput Crossover**     | Flat per-TiB scaling vs. fixed-compute brokers                                                           | **50 MB/s sustained** (~126 TiB/mo) costs **~$5,040/mo (1 sub)** to **~$7,560/mo (2 subs)**—the threshold where NATS JetStream or Kafka on committed compute wins decisively. |

### 3.1 Operational Failure Modes

- **Zombie Subscriptions**: Forgotten staging/debug subscriptions silently multiply monthly throughput bills until deleted or expired.
- **Exactly-Once Delivery Regional Quotas**: Enabling exactly-once delivery introduces stricter regional quota ceilings and higher ack-deadline sensitivity—do not enable it globally when consumers can already be made idempotent (e.g., via Spanner/Postgres primary keys or NATS dedup IDs).
- **No Global Ordering Without Ordering Keys**: Standard Pub/Sub subscriptions deliver out of order across parallel tasks (also documented in the [Confluent Pub/Sub Connector docs](https://docs.confluent.io/kafka-connectors/gcp-pubsub/current/overview.html)); use explicit ordering keys only where strict per-entity sequence is mandatory, accepting reduced single-key throughput.

## 4. Concrete Recommendations for `fleet`, `launchpad`, and Homelab

1. **GCP-Only Scope for Pub/Sub**: Use Pub/Sub strictly when both producer and consumer live inside GCP (Cloud Run Worker Pools, GKE Autopilot, BigQuery/GCS sinks, Vertex AI SMT enrichment) so intra-region transfer stays free ($0) and GCP credits offset throughput bills.
2. **Mandatory Cost-Hygiene Defaults**:
   - Batch sub-1 KB telemetry records at the publisher before calling `Publish` to avoid the 1,000-byte minimum billing markup.
   - Attach **subscription filters** whenever a consumer needs a subset of a topic, and set explicit `expirationPolicy` TTLs on non-production subscriptions to prevent zombie fan-out charges.
   - Keep acknowledged message retention at the shortest practical window (e.g., 24h–7d rather than 31d) unless replay compliance requires longer.
3. **Cross-Cloud & High-Volume Boundary**: Keep Cloudflare Workers/R2 eventing on **Cloudflare Queues** (`launchpad`), and route sustained high-fan-out or >50 MB/s internal streams to **NATS JetStream** or **Apache Kafka 4.4** on Talos (`fleet`).

## 5. Primary References

- [Google Cloud Pub/Sub Release Notes](https://docs.cloud.google.com/pubsub/docs/release-notes) — Official GCP Pub/Sub feature and client-library deprecation log.
- [Google Cloud Pub/Sub Lite Documentation](https://docs.cloud.google.com/pubsub/docs/pubsub-lite-documentation) & [Pub/Sub Pricing](https://cloud.google.com/pubsub/pricing) — Pub/Sub Lite deprecation, Jan 31, 2027 final turndown, and Managed Kafka migration path.
- [Google Cloud Pub/Sub SMTs: Inline Data Transforms & AI Inference (Apr 2026)](https://medium.com/google-cloud/deep-dive-into-google-cloud-pub-sub-single-message-transforms-and-ai-inference-baa920d8103a) & [Cloud Pub/Sub UDFs + Terraform (Jun 2025)](https://medium.com/@kamal.aboulhosn/cloud-pub-sub-udfs-github-terraform-99d62d900c00) — `javascriptUdf` ($40/TiB, `return null` drop) and `aiInference` Vertex AI SMTs.
- [C3X: Pub/Sub Cost Explained — What $40/TiB Actually Buys You (Sep 21, 2026)](https://c3x.dev/blog/gcp-pubsub-cost-explained/) — Fan-out multiplier math, 1,000-byte minimum billing unit, retention storage ($0.27/GiB-mo), subscription filter savings, and 50 MB/s self-hosted crossover.
- [Airbyte: Google Pub/Sub Pricing 2026 (Nov 5, 2026)](https://airbyte.com/learn/google-pub-sub-pricing) — 10 GiB free tier, $50/TiB BigQuery/GCS/import subscriptions, regional transfer tiers, and exactly-once quota caveats.
- [Confluent Google Cloud Pub/Sub Source Connector Docs (Oct 2026)](https://docs.confluent.io/kafka-connectors/gcp-pubsub/current/overview.html) — Ordering, ack-deadline duplication, and CSFLE/CSPE encryption behavior.
