# Quickwit `0.9.0`–`0.9.3` & Tantivy `0.24`–`0.26.1` (2025–2026): Datadog Acquisition, Apache-2.0 Relicense, Object-Storage Splits on R2/S3, Mandatory Security Floor, and vs. ClickHouse for `fleet` and `id`

- **Category**: Databases, AuthZ & Infra (`research-library-lane4`)
- **Status**: Completed (2026-12-28)
- **Next Refresh**: 2027-06-28
- **Refs**: `#20785`
- **Primary Targets**: `developing-today/code` (`fleet` observability/logs, `id` embedded full-text search, Cloudflare R2, Talos Kubernetes)

## Executive Summary

Quickwit (`quickwit-oss/quickwit`) and its underlying pure-Rust full-text search library Tantivy (`quickwit-oss/tantivy`, MIT) underwent a major governance and release transition across 2025–2026:

1. **Datadog Acquisition & Apache-2.0 Relicense (Jan 9, 2025)**: Quickwit's founding team joined Datadog ([Quickwit blog](https://quickwit.io/blog/quickwit-joins-datadog), [Datadog announcement](https://www.datadoghq.com/blog/datadog-acquires-quickwit/)) to build Datadog's Bring-Your-Own-Cloud (BYOC) log product, relicensing Quickwit from **AGPLv3 to Apache-2.0**.
2. **Two-Year Server Gap Followed by `0.9.0`–`0.9.3` (Jul–Oct 2026)**: After `v0.8.2` (Jun 2024), Quickwit shipped **`v0.9.0`** on Jul 25, 2026 ([GitHub Releases](https://github.com/quickwit-oss/quickwit/releases)) making **Ingest V2** the default, adding AWS Lambda leaf-search offload, Jaeger v2, Trino-compatible Elasticsearch endpoints, composite aggregations, SQS ingestion, and optional REST API mTLS—followed rapidly by three mandatory security patch releases culminating in **`v0.9.3` (Oct 22, 2026)**.
3. **Active Tantivy Library Cadence (`0.24.1` → `0.25.0` → `0.26.1`)**: Unlike Quickwit server's slower community cadence, Tantivy shipped continuously through May 2026 ([Tantivy Releases](https://github.com/quickwit-oss/tantivy/releases)), moving to **Rust Edition 2024** (`0.25.0`), replacing `TantivyDocument` with `CompactDoc`, fixing >4 GB multivalued column merges (`u32` → `usize` bitpacker), adding Apache DataSketches HLL (`lg_k=11`) and Java-compatible `sketches-ddsketch`, and fixing `vint`/segment-sorting integer overflows.

For `developing-today/code`, the split between **Tantivy (library)** and **Quickwit (distributed server)** is the decisive architectural takeaway:

- **Tantivy (`>= 0.26.1` + `GHSA-7pph-m7rw-cqhv` columnar dictionary guard)** is a strong, MIT-licensed, pure-Rust embedded full-text engine candidate for local-first `id` search.
- **Quickwit (`>= 0.9.3` mandatory floor)** is a compelling stateless, object-storage-native (Cloudflare R2 / S3) OpenTelemetry log/trace store for `fleet` on Talos Kubernetes—**only** for append-only immutable telemetry and with eyes open to Datadog-driven upstream cadence and ClickHouse overlap.

---

## Architecture & Object-Storage-First Design

Quickwit decouples compute from storage completely, avoiding the local-SSD shard replication and split-brain failure modes of Elasticsearch/OpenSearch:

- **Immutable Splits on Object Storage (S3 / Cloudflare R2 / GCS)**: Indexers ingest append-only JSON/OTel logs or traces, build Tantivy inverted + columnar fast-field indices in memory/local scratch, and publish immutable `.split` files directly to S3-compatible object storage (such as Cloudflare R2).
- **Stateless Searchers & Leaf Offload**: Searcher pods carry zero durable state. For a query, the root searcher prunes candidate splits using metastore time-range/tag metadata, fetches only the needed byte ranges (hotcache + term dictionary + postings/fast fields) from object storage via HTTP range requests, and executes BM25/aggregation plans—optionally offloading leaf split searches to **AWS Lambda** (introduced in `0.9.0`, unifying Quickwit's lambda binary with Datadog BYOC logs).
- **Ingest V2 (Default in `0.9.0`)**: Replaces legacy ingest pipelines on `/api/v1/{index}/ingest` with a distributed write-ahead queue and router/ingester topology for stronger durability and backpressure.
- **Metastore**: Stores index schemas and split metadata in PostgreSQL or object storage (file-backed metastore for single-node/small clusters). **Upgrade caveat (`0.9.0`)**: Quickwit `0.9.x` migrates the metastore irreversibly on first write; upgrading from `0.8.x` requires a metastore backup beforehand for rollback.
- **Parquet / DataFusion Status (`0.9.0` Verified Caveat)**: Upstream release notes explicitly clarify that Parquet metrics and DataFusion code in the repository is an **early prototype not built into `v0.9.0` binaries or Docker images** and is not a supported feature.

---

## 2025–2026 Security Floor (`Quickwit >= 0.9.3` & Tantivy Advisories)

Any `fleet` or `id` deployment evaluating Quickwit or Tantivy must enforce the following verified 2026 security floor ([Quickwit Releases](https://github.com/quickwit-oss/quickwit/releases)):

| Release                     | Date         | Advisory / CVE                        | Impact & Mitigation                                                                                                                                                    |
| :-------------------------- | :----------- | :------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Quickwit `v0.9.1`           | Sep 23, 2026 | `GHSA-55pj-w5q5-r3m6`                 | Unbounded trace search resource usage (`0.5.0`–`0.9.0`); `0.9.1` bounds trace search resource limits.                                                                  |
| Quickwit `v0.9.2`           | Oct 16, 2026 | `GHSA-g85h-2988-4cv8`                 | Kafka client params could execute commands or load libraries (`0.4.0`–`0.9.1`); disables automatic `kinit` for `GSSAPI` unless `QW_KAFKA_KINIT_CMD` is explicitly set. |
| Quickwit `v0.9.2` (Tantivy) | Oct 16, 2026 | `GHSA-7pph-m7rw-cqhv`                 | Oversized columnar dictionaries during Tantivy segment merges; `0.9.2` rejects oversized dictionaries.                                                                 |
| Quickwit `v0.9.3`           | Oct 22, 2026 | `RUSTSEC-2026-0381`, `-0382`, `-0383` | Rejects TLS chains through compromised **emSign** intermediates; removes `emSign ECC Root CA - G3` from bundled root store.                                            |

---

## Tantivy `0.24.1` → `0.26.1` Key Milestones

Verified directly from [quickwit-oss/tantivy/releases](https://github.com/quickwit-oss/tantivy/releases):

- **`v0.24.1` (Apr 24, 2025, MSRV `1.81`, `0.23` skipped)**:
  - Switched bitpacker from `u32` to `usize`, fixing merge crashes on multivalued columns exceeding 4 GB.
  - Replaced `TantivyDocument` with `CompactDoc` (smaller memory footprint, comparable speed); `DateTime` stored at nanosecond precision in doc store; `RegexPhraseQuery` with slop; fast-field range queries on JSON and `str` fields; removed index sorting.
- **`v0.25.0` (Aug 20, 2025)**:
  - Migrated crate to **Rust Edition 2024**; made `zstd` optional in `sstable`; added string fast-field ordering in `TopDocs`.
- **`v0.26.1` (May 10, 2026)**:
  - Regex query grammar, lazy scorers, fast-field fallback for unindexed term queries, `Bytes` fast-field support, composite aggregation merge.
  - Replaced `hyperloglogplus` with **Apache DataSketches HLL (`lg_k=11`)** and adopted Java-compatible `sketches-ddsketch` binary encoding.
  - Fixed `vint` buffer overflow (`#2778`), `ExpUnrolledLinkedList` integer overflow on large datasets (`#2735`), and segment sorting/merge policy truncation integer overflow (`#2846`).

---

## Comparison: Quickwit `0.9.3` vs. ClickHouse `26.x` vs. Grafana Loki vs. Embedded Tantivy

| Dimension                           | Quickwit `0.9.3`                                    | ClickHouse `25.8`–`26.12`                      | Grafana Loki                                    | Embedded Tantivy `0.26.1`                  |
| :---------------------------------- | :-------------------------------------------------- | :--------------------------------------------- | :---------------------------------------------- | :----------------------------------------- |
| Primary engine                      | Rust + Tantivy inverted/columnar splits             | C++ MergeTree columnar + Iceberg/Vortex        | Go chunked log streams + label index            | Pure-Rust embedded library (MIT)           |
| Storage model                       | Stateless over S3/R2 immutable splits               | Local SSD or SharedMergeTree (commercial) / S3 | Object storage chunks + minimal index           | Local mmap / custom `Directory` trait      |
| Full-text log search                | **First-class** (inverted index + BM25)             | Token/bloom/inverted indexes (secondary)       | Regex scan over chunks (no full inverted index) | **First-class** (in-process, zero network) |
| Mutable docs / updates              | **Unsupported** (append-only `_bulk` create)        | ReplacingMergeTree / lightweight mutations     | Unsupported (append-only logs)                  | Supported (delete + re-index segment)      |
| License & governance                | Apache-2.0; Datadog-stewarded (slow server cadence) | Apache-2.0 core (SharedMergeTree non-FOSS)     | AGPLv3                                          | MIT; active community + Datadog/ParadeDB   |
| Best fit in `developing-today/code` | Optional `fleet` OTel logs/traces on R2             | Primary analytical/metrics/OLAP store          | Skip if Quickwit or ClickHouse is deployed      | Embedded full-text search inside `id`      |

Distinction between verified facts and vendor claims:

- **Verified facts**: Jan 2025 Datadog acquisition & Apache-2.0 relicense, `0.9.0`–`0.9.3` release dates and advisories (`GHSA-55pj-w5q5-r3m6`, `GHSA-g85h-2988-4cv8`, `GHSA-7pph-m7rw-cqhv`, `RUSTSEC-2026-0381..0383`), Ingest V2 default, prototype-only status of Parquet/DataFusion in `0.9.0`, and Tantivy `0.24.1`–`0.26.1` changelog items.
- **Vendor-reported scale claims**: Binance running a 100 PB log service indexing 1.6 PB/day and Mezmo running multi-petabyte production logs on Quickwit are reported by Quickwit's founders ([blog](https://quickwit.io/blog/quickwit-joins-datadog)); independent third-party reproductions at that scale are not published.

---

## Failure Modes, Cross-Platform & Wasm/Android Implications

1. **Governance & Release Cadence Risk (Quickwit Server)**: The 25-month gap between `0.8.2` (Jun 2024) and `0.9.0` (Jul 2026)—with Datadog's team focused on Datadog BYOC logs—means Quickwit server feature velocity is tied to Datadog's roadmap, even though security patches (`0.9.1`–`0.9.3`) shipped promptly in late 2026.
2. **Not for Mutable Application Search**: Quickwit's Elasticsearch-compatible `_bulk` API accepts only `create` actions and skips updates/deletes; upstream docs explicitly advise against using Quickwit for mutable application/e-commerce search.
3. **Cloudflare R2 Class-A/B Request Amplification**: Object-storage split search relies on HTTP range GETs (Class B operations) and split uploads/merges (Class A). High-churn tiny splits amplify R2 Class A costs unless `commit_timeout_secs` and merge policies are tuned to produce larger splits (tens to hundreds of MB).
4. **Wasm & Android (`id`)**: Quickwit server is Linux/macOS server-only (70–78 MB prebuilt binaries for `x86_64` and `aarch64`). **Tantivy** (`0.26.1`) compiles cleanly for Linux/macOS/Windows/Android native Rust (`aarch64-linux-android` via `MmapDirectory` or `RamDirectory`, respecting 16 KB page alignment on Android), whereas `wasm32-unknown-unknown` requires disabling `mmap`/threadpools and using in-memory/custom `Directory` adapters (making it viable only for small read-only browser indices).

---

## Concrete Relevance & Recommendations for `developing-today/code`

1. **Evaluate Embedded Tantivy (`>= 0.26.1`) for Local-First Full-Text Search in `id`**:
   - Pure-Rust, MIT-licensed, Edition 2024, zero JVM/C++ FFI, and supports custom `Directory` backends (useful for content-addressed/encrypted blob stores in `id`). Audit `cargo-deny` for `GHSA-7pph-m7rw-cqhv` (oversized columnar dictionary rejection during merges).
2. **Use Quickwit (`>= 0.9.3`) on Talos + Cloudflare R2 Only If `fleet` Needs Dedicated High-Volume Full-Text Log/Trace Search**:
   - Stateless pods + R2 zero-egress storage fit `fleet`'s Talos Kubernetes + Cloudflare R2 architecture cleanly, with optional REST mTLS (`0.9.0`) pairing naturally with SPIFFE/cert-manager.
   - If `fleet` already standardizes on ClickHouse for telemetry/analytics, avoid running both Quickwit and ClickHouse unless full-text inverted-index log search cost/latency justifies a second operational plane.
3. **Enforce `Quickwit >= 0.9.3` & Metastore Backup Gates**:
   - Never deploy Quickwit `< 0.9.3` (due to emSign TLS `RUSTSEC-2026-0381..0383`, Kafka `GHSA-g85h-2988-4cv8`, and unbounded trace search `GHSA-55pj-w5q5-r3m6`).

---

## Cross-Links & Related Catalog Entries

- [ClickHouse 25.8–26.12: Iceberg, Vortex, QBit Vectors & SharedMergeTree FOSS Boundary](./clickhouse-258-to-2612-2025-2026-iceberg-vortex-qbit-vectors-adaptive-codecs-and-sharedmergetree-foss-boundary-for-fleet-and-atlas-2026.md)
- [Cloudflare R2 (2025–2027): Pricing Shift, 100 Gbps Bandwidth, Local Uploads & Nix Cache Economics](./cloudflare-r2-2025-2026-2027-pricing-shift-100gbps-bandwidth-local-uploads-data-catalog-billing-and-nix-cache-economics-for-fleet-and-atlas-2026.md)
- [Cloudflare Basin SQL & Basin Catalog GA (Late 2026)](./cloudflare-basin-sql-and-basin-catalog-ga-late-2026-datafusion-iceberg-rest-compaction-pricing-and-limits-vs-ducklake-lakekeeper-and-bigquery-2026.md)
- [Cloudflare Vectorize V2 (2025–2026) vs. LanceDB & pgvectorscale](./cloudflare-vectorize-v2-2025-2026-50k-indexes-namespaces-metadata-prefiltering-pricing-and-hybrid-search-gaps-vs-lancedb-and-pgvectorscale-2026.md)
- [Apache Kafka 4.0–4.4 KRaft-Only & Diskless vs. Redpanda, AutoMQ & NATS JetStream](./apache-kafka-40-to-44-2025-2026-kraft-only-kip932-share-groups-kip1150-diskless-vs-redpanda-2622-automq-174-and-nats-jetstream-for-fleet-talos-and-r2-2026.md)
- [Cloudflare Queues (2025–2026) & R2 Events vs. NATS JetStream & Kafka](./cloudflare-queues-2025-2026-pull-consumers-5k-mps-jurisdictions-64kb-chunk-pricing-and-r2-events-vs-nats-jetstream-and-kafka-for-fleet-and-launchpad-2026.md)

## Primary References

- [quickwit-oss/quickwit Releases (`v0.9.0`–`v0.9.3`)](https://github.com/quickwit-oss/quickwit/releases)
- [quickwit-oss/tantivy Releases (`v0.24.1`–`v0.26.1`)](https://github.com/quickwit-oss/tantivy/releases)
- [Quickwit Blog — Quickwit Joins Datadog (Jan 9, 2025)](https://quickwit.io/blog/quickwit-joins-datadog)
- [Datadog Blog — Datadog Acquires Quickwit (Jan 9, 2025)](https://www.datadoghq.com/blog/datadog-acquires-quickwit/)
- [Quickwit Documentation — Index Configuration (`0.9.0`)](https://quickwit.io/docs/configuration/index-config)
