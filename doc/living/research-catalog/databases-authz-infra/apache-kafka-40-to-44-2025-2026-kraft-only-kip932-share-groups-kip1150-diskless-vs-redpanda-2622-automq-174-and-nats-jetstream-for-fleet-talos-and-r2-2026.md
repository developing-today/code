# Apache Kafka `4.0`–`4.4.0` (2025–2026): KRaft-Only, `KIP-932` Share Groups GA, and `KIP-1150` Diskless Status vs. Redpanda `v26.2.2`, AutoMQ `1.7.4`, WarpStream, and NATS JetStream for `fleet`, Talos, and Cloudflare R2

- **Status**: Living Research Reference (Verified December 2026)
- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Primary Issue Reference**: Refs #20785
- **Scope**: Architectural evolution of Apache Kafka `4.0.0` through `4.4.0` (KRaft-only consensus, `KIP-848` next-gen consumer rebalance, `KIP-932` Queues/Share Groups + DLQs, tiered storage `KIP-1023`, and `KIP-1150`/`KIP-1163` diskless roadmap), comparison against Kafka-protocol engines (`Redpanda v26.2.2`, `AutoMQ 1.7.4`, `WarpStream` under IBM/Confluent) and non-Kafka alternatives (`NATS JetStream`, `Cloudflare Pipelines/Basin`, PostgreSQL), and deployment guidance on Talos Linux + Strimzi + Cloudflare R2.
- **Related Catalog Notes**:
  - [Valkey 9.2 Forkless Cache and Streams vs. NATS JetStream and rqlite](./valkey-92-forkless-cache-and-streams-vs-nats-jetstream-and-rqlite-for-id-fleet-and-super-2026.md)
  - [Cloudflare Basin Pipelines GA, Iceberg Sinks, and `cf-cli`](./cloudflare-basin-pipelines-ga-iceberg-sinks-and-cf-cli-cloudflare-config-ts-2026.md)
  - [Apache Paimon 1.0 LSM Streaming Lakehouse vs. Iceberg v3, Hudi 1.0, and DuckLake](./apache-paimon-10-lsm-streaming-lakehouse-vs-iceberg-v3-hudi-10-and-ducklake-2026.md)
  - [RisingWave v2.8 to v3.2-rc1 Rust Streaming SQL and Iceberg v3](./risingwave-v28-to-v32-rc1-2025-2026-rust-streaming-sql-hummock-object-store-lsm-datafusion-iceberg-v3-open-core-boundary-and-vs-materialize-feldera-for-fleet-atlas-and-launchpad-2026.md)
  - [ClickHouse 25.8 to 26.12 Iceberg, Vortex, QBit Vectors, and SharedMergeTree](./clickhouse-258-to-2612-2025-2026-iceberg-vortex-qbit-vectors-adaptive-codecs-and-sharedmergetree-foss-boundary-for-fleet-and-atlas-2026.md)
  - [VictoriaLogs 1.57, VictoriaTraces, and GreptimeDB 1.3.3/1.4.0-beta on Talos and R2](./victorialogs-157-victoriatraces-and-greptimedb-133-140-beta-2025-2026-high-cardinality-observability-vs-loki-and-clickhouse-on-talos-and-r2-2026.md)

## 1. Executive Summary

Between March 2025 and October 2026, Apache Kafka completed its biggest architectural reset in a decade across five `4.x` releases (`4.0.0` through `4.4.0`), while the commercial Kafka ecosystem consolidated around object-storage ("diskless") streaming and M&A:

1. **ZooKeeper Is Gone (`4.0.0`, Mar 18, 2025)**: Every `4.x` release is **KRaft-only** (built-in Raft metadata quorum with `KIP-996` Pre-Vote). Legacy ZooKeeper clusters must bridge through Kafka `3.9` before upgrading to `4.x` ([Apache Kafka 4.0.0 Announcement](https://kafka.apache.org/blog/2025/03/18/apache-kafka-4.0.0-release-announcement/); [Apache Kafka in 2026](https://www.ajayk.sh/blog/apache-kafka-2026-kraft-diskless/)).
2. **Queues / Share Groups Reached Production (`4.2.0`, Feb 2026) + DLQs (`4.4.0`, Oct 22, 2026)**: `KIP-932` (Queues for Kafka) graduated from Early Access (`4.0`) and Preview (`4.1`) to **production-ready in `4.2.0`**, allowing cooperative record-level acknowledgment on standard Kafka topics without strict 1-consumer-per-partition coupling; `4.4.0` added dead-letter queues for share groups (`share.version=2`).
3. **Diskless Apache Kafka Is Accepted Directionally, Not Shipped**: `KIP-1150` (Diskless Topics umbrella) passed on March 2, 2026 with 9 binding votes, but its core implementation proposal (`KIP-1163`, Diskless Core) remains "Under Discussion" with no target release as of late 2026 ([Apache Kafka in 2026](https://www.ajayk.sh/blog/apache-kafka-2026-kraft-diskless/)). Today, true S3/R2-backed diskless Kafka comes from **AutoMQ `1.7.4`** (Apache-2.0), **WarpStream** (acquired by Confluent in Sept 2024, and now inside **IBM** after IBM's ~$11B Confluent acquisition closed on March 17, 2026), or Aiven's Inkless fork.
4. **Kubernetes / Strimzi Version Lag**: As of November 2026, the supported Kafka lines are **`4.4.0`**, **`4.3.2`**, and **`4.2.2`**, while **Strimzi `1.3.1`** tops out at **Kafka `4.3.2`** — verify operator support before targeting `4.4.0` on Talos Kubernetes.

For `developing-today/code`, Kafka should remain an **opt-in tier only when 3+ independent high-throughput consumers need replayable partitioned logs or Kafka-protocol ecosystem compatibility** (e.g., Debezium CDC -> RisingWave/ClickHouse). For lightweight RPC, work queues, and control-plane messaging in `fleet` and `super`, **NATS JetStream** (single Go binary, zero JVM, leaf-node federation) remains dramatically simpler; for edge-to-lakehouse event ingestion into Cloudflare R2, **Cloudflare Pipelines/Basin** avoids running broker clusters altogether.

## 2. Apache Kafka `4.0`–`4.4.0` Feature Progression

| Release | Date | Headline KIPs & Operational Impact |
| :--- | :--- | :--- |
| **`4.0.0`** | Mar 18, 2025 | **KRaft-only** (ZooKeeper removed); **`KIP-848`** Next-Gen Consumer Rebalance GA (eliminates stop-the-world rebalances; server-enabled by default, clients opt in via `group.protocol=consumer`); **`KIP-890`** Transactions Server-Side Defense Phase 2 (zombie-transaction mitigation); **`KIP-932`** Share Groups (Early Access); **`KIP-966`** Eligible Leader Replicas (ELR, Preview); **`KIP-996`** KRaft Pre-Vote; **`KIP-1106`** duration-based `auto.offset.reset`. |
| **`4.1.0`** | Sep 2–4, 2025 | **`KIP-932`** Share Groups promoted to Preview; **`KIP-1071`** Streams Rebalance Protocol (Early Access, moves Kafka Streams assignment to broker coordinator); **`KIP-1101`** memory-efficient rack-aware assignment for hundreds of group members; **`KIP-1118`** Producer network-thread deadlock guard (`flush()` inside `send()` callback throws instead of deadlocking); **`KIP-1050`** consistent Transaction error handling for non-Java clients ([Confluent 4.1 Guide](https://www.confluent.io/blog/introducing-apache-kafka-4-1/)). |
| **`4.2.0`** | Feb 2026 | **`KIP-932` Share Groups / Queues GA (production-ready)** — enables RabbitMQ/SQS-style competing-consumer work queues directly over Kafka topics. |
| **`4.3.x`** | Mid-2026 (`4.3.2` supported) | Tiered storage refinements including **`KIP-1023`** (followers fetch from tiered remote offsets) and `remote.copy.lag` delayed uploads; highest Kafka line supported by **Strimzi `1.3.1`** as of Nov 2026. |
| **`4.4.0`** | Oct 22, 2026 | **Dead-letter queues (DLQs) for Share Groups** (requires `share.version=2`), further tiered-storage polish; latest active release line alongside `4.3.2` and `4.2.2`. |

## 3. Kafka-Protocol Engines vs. NATS JetStream & Edge Pipelines (Late 2026)

| Engine | Architecture & Storage | License / Governance (Dec 2026) | Latest Verified Version | Best Fit & Key Trade-Off |
| :--- | :--- | :--- | :--- | :--- |
| **Apache Kafka** | JVM broker + KRaft + local NVMe + optional Tiered Storage (`KIP-1150` diskless not yet shipped) | Apache-2.0 (ASF) | `4.4.0` (Oct 22, 2026; Strimzi `1.3.1` max `4.3.2`) | Unmatched ecosystem compatibility and now native Share Groups (`4.2+`); still pays cross-AZ replication cost on write path and JVM heap/GC tuning. |
| **AutoMQ** | Kafka fork writing WAL/segments directly to S3-compatible object storage (R2/GCS/S3) | **Apache-2.0** | `1.7.4` (Aug 29, 2026) | Eliminates cross-AZ broker replication bills and scales brokers statelessly on Kubernetes; higher p99 produce latency (object-store round-trip) than local NVMe Kafka. |
| **Redpanda** | C++ Seastar thread-per-core Kafka-API broker (not a Kafka fork) + Cloud Topics | **BSL 1.1** (converts to Apache-2.0 after 4 years) | `v26.2.2` (Aug 22, 2026) | Single binary, zero JVM, low tail latency on bare-metal NVMe (strong match for Talos + LINSTOR if Kafka wire protocol is mandatory); BSL 1.1 restricts hosted/managed-service resale. |
| **WarpStream** | Stateless BYOC agents writing straight to object storage | Proprietary SaaS/BYOC (**IBM**, via $11B Confluent acquisition closed Mar 17, 2026) | Managed / BYOC | Zero-ops diskless Kafka for cloud VPCs, but proprietary vendor lock-in inside IBM/Confluent. |
| **NATS JetStream** | Single Go binary, Raft streams + KV + Object Store + Leaf Nodes | Apache-2.0 (CNCF Graduated Nov 2026) | `2.15.x` (late 2026) | Lowest operational footprint for `fleet`/`super` RPC, control planes, and homelab-to-cloud leaf meshes; does not speak Kafka wire protocol. |
| **Cloudflare Pipelines / Basin** | Managed edge ingestion straight to **R2 Iceberg** tables | Managed Cloudflare service | GA (2026) | Zero broker management for high-volume edge telemetry landing in R2 Iceberg/DuckLake; not a general low-latency pub/sub bus. |

*Sources: [Apache Kafka 4.0.0 Blog](https://kafka.apache.org/blog/2025/03/18/apache-kafka-4.0.0-release-announcement/), [Confluent 4.1 Blog](https://www.confluent.io/blog/introducing-apache-kafka-4-1/), [Ajay K — Apache Kafka in 2026 (Nov 10, 2026)](https://www.ajayk.sh/blog/apache-kafka-2026-kraft-diskless/), [Andrew Baker — Apache Kafka 4.x (Feb 17, 2026)](https://andrewbaker.ninja/2026/02/17/apache-kafka-4-x-what-kraft-and-zookeeper-removal-mean/).*

## 4. Operational Failure Modes & Migration Gotchas

1. **`KIP-848` Requires Explicit Client Opt-In**: Upgrading brokers to Kafka `4.0+` enables the next-gen rebalance protocol on the server side, but existing consumers keep triggering stop-the-world classic rebalances until clients explicitly set `group.protocol=consumer`.
2. **Tiered Storage Shrinks Disk Bills, Not Cross-AZ Egress**: Standard Kafka tiered storage (`4.0`–`4.4`) still replicates every produced batch synchronously across broker AZs before offloading closed segments to object storage. Only true diskless architectures (`AutoMQ`, `WarpStream`, or future `KIP-1163`) remove cross-AZ write-path replication.
3. **Share Groups (`KIP-932`) Are Cooperative Consumption, Not Full RabbitMQ Parity**: Share groups solve competing-consumer work distribution and gained DLQs in `4.4.0` (`share.version=2`), but complex routing exchanges, per-message priority queues, and ad-hoc delay schedules remain cleaner in NATS JetStream or PostgreSQL (`SKIP LOCKED`).
4. **Strimzi Operator Ceiling on Kubernetes**: Running Strimzi `1.3.1` on Talos Kubernetes caps managed clusters at Kafka `4.3.2` — attempting to deploy `4.4.0` share-group DLQs requires waiting for the next Strimzi minor release or managing custom operand images.

## 5. Concrete Relevance to `developing-today/code`

- **Default Rule for `fleet`, `super`, and `launchpad`**: Apply the **"three-consumer test"** before introducing any Kafka-compatible cluster. If fewer than three independent services need the same durable, replayable partitioned log, use **NATS JetStream** (for real-time pub/sub, RPC, and edge leaf-nodes) or **PostgreSQL** (`SKIP LOCKED` / logical replication).
- **Homelab / Talos Linux Streaming Tier**: If a Kafka-protocol consumer ecosystem (e.g., Debezium CDC into RisingWave or ClickHouse) is required on Talos + LINSTOR NVMe:
  - Choose **AutoMQ `1.7.4` (Apache-2.0)** backed by **Cloudflare R2** (or local MinIO/Garage S3) for latency-tolerant, high-retention analytical logs and CDC streams with zero cross-AZ replication overhead.
  - Choose **Apache Kafka `4.3.2` via Strimzi `1.3.1`** (or `4.4.0` once Strimzi supports it) when strict upstream ASF governance and `KIP-932` Share Groups are required.
  - Evaluate **Redpanda `v26.2.2`** only for internal non-resold ultra-low-latency NVMe workloads where BSL 1.1 licensing is acceptable.
- **Rust & Wasm/Android Client Ergonomics**: Rust services in `fleet`/`id` speaking Kafka typically rely on `rdkafka` (C `librdkafka` FFI, awkward for cross-compiling to `musl`/Android) or pure-Rust `rskafka` (lacking full `KIP-848`/`KIP-932` parity). By contrast, `async-nats` is pure Rust, compiles cleanly across Linux/macOS/Android, and pairs directly with Cloudflare Workers WebSockets — reinforcing NATS JetStream as our primary internal bus.

## 6. Open Questions & Follow-Up Verification

1. **Track `KIP-1163` (Diskless Core) & Strimzi `4.4.0` Support**: Re-check `KIP-1163` voting status and Strimzi operator support for Kafka `4.4.0` (`share.version=2` DLQs) in Q2 2027.
2. **Verify `AutoMQ 1.7.4` on Cloudflare R2**: Test `AutoMQ` S3 API compatibility against Cloudflare R2 (multipart upload, conditional puts, and p99 produce latency from Talos homelab).
3. **Queue Next Lane 4 Follow-Ups**: (a) **FerrisKey `0.10.1` (CNCF Sandbox candidate, Rust Keycloak-compatible IdP with Cedar + AuthZEN 1.0)** vs. Keycloak `26.8.1` and Kanidm `1.12`; (b) **ClickHouse `pg_clickhouse` & Crunchy/Snowflake `pg_lake` (Iceberg on R2)** vs. DuckLake 1.1.

## 7. References

1. [Apache Kafka Blog — Apache Kafka 4.0.0 Release Announcement (Mar 18, 2025)](https://kafka.apache.org/blog/2025/03/18/apache-kafka-4.0.0-release-announcement/) — ZooKeeper removal, KRaft-only milestone, `KIP-848` GA, `KIP-890`, `KIP-932` Early Access, `KIP-966`, `KIP-996`, `KIP-1106`.
2. [Confluent Blog — Apache Kafka 4.1 Release: New Features & Upgrade Guide (Sep 4, 2025)](https://www.confluent.io/blog/introducing-apache-kafka-4-1/) — `KIP-932` Preview, `KIP-1071` Streams Rebalance Protocol, `KIP-1050`, `KIP-1101`, `KIP-1118`.
3. [Ajay K — Apache Kafka in 2026: Kafka 4.4, No ZooKeeper, Queues and Diskless (Nov 10, 2026)](https://www.ajayk.sh/blog/apache-kafka-2026-kraft-diskless/) — Independent late-2026 status of Kafka `4.4.0`/`4.3.2`/`4.2.2`, Share Groups GA & DLQs, `KIP-1150`/`KIP-1163` diskless status, Redpanda `v26.2.2`, AutoMQ `1.7.4`, IBM's March 17, 2026 Confluent acquisition, and Strimzi `1.3.1` ceiling.
4. [Andrew Baker — Apache Kafka 4.x: What KRaft and ZooKeeper Removal Mean (Feb 17, 2026)](https://andrewbaker.ninja/2026/02/17/apache-kafka-4-x-what-kraft-and-zookeeper-removal-mean/) — Operator migration prioritization across `3.9` -> `4.x`, `KIP-848` opt-in, and Iceberg topic compute trade-offs.
5. [Red Hat Developer — Kafka Monthly Digest: September 2025 (Oct 1, 2025)](https://developers.redhat.com/blog/2025/10/01/kafka-monthly-digest-september-2025) — `4.1.0` release timeline and `4.2.0` release planning.
