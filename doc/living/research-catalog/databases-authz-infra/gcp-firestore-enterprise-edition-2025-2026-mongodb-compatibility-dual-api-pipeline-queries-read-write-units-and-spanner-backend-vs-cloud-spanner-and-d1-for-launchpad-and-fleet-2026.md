# Google Cloud Firestore Enterprise Edition (2025–2026): MongoDB Wire Compatibility, Dual API Mode, Pipeline Queries, and Byte-Tranche Billing vs. Cloud Spanner, Cloudflare D1/DO, and Turso

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-03-27`
- **Primary Issue / Epic**: `Refs #20785`
- **Relevance**: `launchpad`, `fleet`, `id`, `super`, GCP/Cloudflare multi-cloud persistence

## 1. Executive Summary & Evolution (2025–2026)

Between August 2025 and December 2026, Google Cloud transformed Firestore from a rigid, index-gated Firebase document store into a two-tier serverless document platform by shipping **Firestore Enterprise Edition** alongside the legacy **Standard Edition** ([Firestore Editions Overview](https://docs.cloud.google.com/firestore/native/docs/editions-overview)). The headline shift is not merely wire-level MongoDB compatibility, but a ground-up replacement of the query engine, storage tier, indexing defaults, and billing unit:

| Milestone | Date | Verified Change | Primary Source |
| :--- | :--- | :--- | :--- |
| MongoDB Compatibility GA | `2025-08-26` | General availability of Firestore Enterprise Edition with MongoDB-compatible wire API, unique indexes, and managed bulk delete/import/export. | [Google Data Cloud 2025](https://cloud.google.com/blog/products/data-analytics/whats-new-with-google-data-cloud-2025), [MongoDB Compat Release Notes](https://docs.cloud.google.com/firestore/mongodb-compatibility/docs/release-notes) |
| Query Insights & Cloning GA | `2025-09-02` / `2025-10-27` | Query Insights GA for MongoDB compatibility; timestamp-based database cloning GA. | [MongoDB Compat Release Notes](https://docs.cloud.google.com/firestore/mongodb-compatibility/docs/release-notes) |
| Native Mode & Pipeline Queries | `2026-01-15` | Enterprise Edition adds Firestore Native mode support and the new Pipeline operations query interface. | [Firestore Release Notes](https://docs.cloud.google.com/firestore/docs/release-notes) |
| 16 MiB Docs, Pipeline GA, Change Streams | `2026-04-20` | Document ceiling raised from 1 MiB to **16 MiB** (MongoDB compat); Pipeline operations GA; Change Streams and `$lookup` (`let`/`pipeline`) added; `$text` and `$near` preview. | [MongoDB Compat Release Notes](https://docs.cloud.google.com/firestore/mongodb-compatibility/docs/release-notes) |
| Text & Geospatial Search GA | `2026-10-19` | Full-text search (`$text`) and geospatial queries (`$near`) reach GA on Enterprise Edition. | [MongoDB Compat Release Notes](https://docs.cloud.google.com/firestore/mongodb-compatibility/docs/release-notes) |
| Dual API Mode & Native 16 MiB | `2026-12-14` | Enterprise databases can enable **both** the Firestore Native API and MongoDB compatibility API simultaneously (mutable post-creation); Native mode limit raised to **16 MiB**; real-time updates become toggleable per database. | [Firestore Release Notes](https://docs.cloud.google.com/firestore/docs/release-notes) |

**Bottom line for `developing-today/code`**: Firestore Enterprise fixes Standard Edition's two biggest architectural blockers—the 1 MiB document wall and mandatory covered indexes—while cutting small-document read pricing by **6x** (`$0.05` per 1M 4 KiB Read Units vs. `$0.30` per 1M reads in `us-central1`). However, it introduces subtle correctness traps (non-normalized sort ordering, dense default indexes, index-entry write billing, and separate Realtime Update Unit billing) and remains strictly a proprietary GCP-managed service. For `id` (local-first/P2P) and `fleet` (Talos/homelab/Cloudflare), it is a strong **GCP-side serverless managed option** for bursty multi-region document state, not a replacement for self-hosted SQLite/Postgres or Cloudflare Durable Objects.

## 2. Architecture: Standard Edition vs. Enterprise Edition

Firestore Enterprise runs on an SSD-only storage tier paired with a new advanced query engine supporting **180+ pipeline stages and operators** (aggregations, arithmetic, arrays, sets, type conversions, and subquery joins) ([Firestore Editions Overview](https://docs.cloud.google.com/firestore/native/docs/editions-overview)). Crucially, **both** editions share strong consistency for reads, multi-region **99.999%** / regional **99.99%** SLAs, CMEK, scheduled backups, and 7-day 1-minute-granularity PITR, while diverging sharply on indexing, query semantics, and billing ([Query Interfaces Overview](https://docs.cloud.google.com/firestore/native/docs/query-data/understanding-core-pipelines)):

| Dimension | Firestore Standard Edition | Firestore Enterprise Edition |
| :--- | :--- | :--- |
| **APIs / Access Modes** | Native mode **or** Datastore mode (mutually exclusive; mutable only when empty). | Native mode (Core + Pipeline) **and/or** MongoDB compatibility API (both enabled simultaneously as of Dec 14, 2026). |
| **Max Document Size** | `1 MiB` (max 20 nesting levels, 40,000 index entries / 8 MiB). | **`16 MiB`** (both MongoDB compat and Native mode as of Dec 14, 2026). |
| **Indexing Policy** | Automatic single-field indexes on all fields; **all queries require covered indexes**. | **No automatic indexes**; queries run with or without indexes (unindexed scans cost Read Units). Supports unique, dense (default), and sparse indexes. |
| **Sort Normalization** | Deterministic: automatically appends inequality fields and `__name__` to `orderBy`. | **No sort normalization**: `sort a ASC` returns arbitrary tie-break order unless `__name__` is explicitly included in the index and sort clause. |
| **Index Write Billing** | Free (included in document write charge). | **1 Write Unit per 1 KiB** of index entry size written. |
| **Storage Tier** | Hybrid SSD & HDD. | **SSD-only** (vendor-claimed up to 5x lower tail latency and 8x bursty traffic headroom). |
| **Base Billing (`us-central1`)** | Reads `$0.30`/M docs; Writes `$0.90`/M docs; Deletes `$0.10`/M docs. | **Read Units (4 KiB)**: `$0.05`/M; **Write Units (1 KiB, writes+deletes)**: `$0.26`/M. |
| **Real-Time Updates (`us-central1`)** | Included in document Read billing (`$0.30`/M). | Separate **Realtime Update Units** SKU: `$0.30`/M per 4 KiB tranche (can be disabled per DB as of Dec 14, 2026). |

## 3. Design Trade-Offs, Failure Modes & Migration Gotchas

1. **Unindexed Collection Scans & Cost Runaways**: Because Enterprise does not reject unindexed queries, a missing composite index silently degrades into a collection scan billed at 1 Read Unit per 4 KiB scanned. Production deployments must wire **Query Explain** and **Query Insights** (which added automated composite index recommendations on Dec 1, 2026) into CI/staging gates before traffic ramps ([MongoDB Compat Release Notes](https://docs.cloud.google.com/firestore/mongodb-compatibility/docs/release-notes)).
2. **Non-Deterministic Pagination Bugs**: Migrating Standard Edition cursor pagination (`startAfter`) to Enterprise without auditing `orderBy` clauses can produce skipped or duplicated rows whenever the primary sort key has ties, because Enterprise does not auto-append `__name__` ([Query Interfaces Overview](https://docs.cloud.google.com/firestore/native/docs/query-data/understanding-core-pipelines)).
3. **Dense Index Default Amplification**: Standard indexes are sparse by default; Enterprise indexes are **dense** by default (indexing documents even when none of the indexed fields exist). On heterogeneous collections, dense indexes burn Write Units (`1 WU / 1 KiB`) and storage unnecessarily unless explicitly configured as sparse.
4. **Wide-Document Write Economics**: While `<4 KiB` reads are 6x cheaper on Enterprise (`$0.05`/M vs. `$0.30`/M), a 100 KiB document update with several secondary indexes can easily consume `>100` Write Units (`$0.026` per 1,000 updates), flipping the cost advantage if hot documents are mutated frequently instead of split into subcollections.
5. **Transaction & Consistency Boundaries**: Firestore ACID transactions remain bounded within a single database (optimistic concurrency control, retries on contention, 60-second idle / 270-second max lifetime) and cannot span multiple databases or provide Spanner's global relational SQL/TrueTime external-consistency multi-table DML.
6. **Standard-to-Enterprise Migration Limits**: Google's `firestore-to-firestore` Dataflow template requires PITR enabled on the Standard source (otherwise read-time snapshots expire after 1 hour) and **does not migrate indexes, TTL policies, backups, PITR, or CMEK** ([Migrate Standard to Enterprise](https://docs.cloud.google.com/firestore/native/docs/migrate-standard-to-enterprise)). Pre-creating indexes before migration slows backfill writes; post-creating indexes causes unindexed scans until builds complete.

## 4. Verified Facts vs. Vendor Claims vs. Open Questions

- **Verified Facts**: Release dates (`2025-08-26` GA through `2026-12-14` dual API & 16 MiB Native mode), `us-central1` SKU rates (`$0.05`/M 4 KiB Read Units, `$0.26`/M 1 KiB Write Units, `$0.30`/M 4 KiB Realtime Update Units), dense-by-default indexing, lack of sort-order normalization, and Dataflow migration exclusions are documented directly in Google Cloud primary docs.
- **Vendor Claims (Unverified Independently)**: Google's claims of "up to 5x improved performance over Standard edition, especially at tail latencies" and "up to 8x higher bursty network traffic" ([Firestore Editions Overview](https://docs.cloud.google.com/firestore/native/docs/editions-overview)) lack published p99/p999 workload distributions or reproducible YCSB harness parameters.
- **Open Questions / Gaps**: Exact wire-protocol parity matrix for MongoDB 7/8 drivers under complex `$lookup` + Change Streams + multi-document transactions under contention, and whether dual-API writes from MongoDB drivers trigger identical Firestore Native real-time listener latencies and security-rule evaluations.

## 5. Cross-Platform, Wasm, Android & Comparison Matrix

Firestore Enterprise retains full Native mode SDK support for **Android (Kotlin/Java)**, **Web/Wasm**, and server runtimes with local offline persistence and real-time listeners—while simultaneously allowing backend Rust/Go/Node services (or existing MongoDB ecosystem tools like `mongosh`/Compass) to connect via the MongoDB wire API on the exact same database.

| System | Scale-to-Zero / Pricing Floor | Document / Relational Model | Offline / Mobile / Wasm | Multi-Region Strong Consistency | Self-Hostable / Lock-In |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Firestore Enterprise** | True scale-to-zero (`$0.05`/M 4 KiB RU) | Document + 180+ Pipeline ops + MongoDB API (`16 MiB` docs) | First-class Android/Web offline + real-time listeners | Yes (`99.999%` SLA, single-DB OCC txns) | GCP-only (MongoDB wire API lowers app rewrite cost) |
| **Cloud Spanner** | High node floor (~`$0.90`/node-hr) | Relational SQL + Property Graph (ISO GQL) + Vectors | No native client offline sync | Yes (TrueTime external consistency, global ACID) | GCP-only (+ Spanner Omni preview) |
| **Cloudflare D1 / DO SQLite** | Scale-to-zero / usage-based | Embedded SQLite per Durable Object / D1 | Edge-local; client sync requires custom/PowerSync layer | Single-primary DO / D1 Sessions sequential consistency | Cloudflare Workers (`workerd` OSS, state proprietary) |
| **Turso / libSQL** | Scale-to-zero / embedded | SQLite-compatible relational + MVCC (`BEGIN CONCURRENT`) | First-class embedded Rust/Wasm/Android local replicas | Primary + embedded/edge read replicas | Open-source self-hostable |

## 6. Concrete Relevance to `developing-today/code`

- **`launchpad` (GCP / Cloudflare multi-cloud SaaS control plane)**: If `launchpad` uses GCP credits for a multi-region serverless document store (tenant metadata, event logs, workflow artifacts up to 16 MiB) without paying Cloud Spanner's minimum node floor, **Firestore Enterprise Edition** with **real-time updates disabled** (`2026-12-14` toggle) gives `$0.05`/M 4 KiB reads and MongoDB wire portability while avoiding Standard Edition's 1 MiB ceiling.
- **`id` (local-first P2P Rust/Wasm/Android app)**: Do **not** couple `id` to Firestore—`id` requires peer-to-peer/local-first sovereignty (Iroh + Willow / Turso / PowerSync). However, Firestore Enterprise's **4 KiB read-tranche / 1 KiB write-tranche** accounting and **dense vs. sparse index** discipline are useful cost-modeling benchmarks when comparing managed cloud sync against self-hosted relays.
- **`fleet` & `super` (Talos/Kubernetes/homelab)**: Keep primary operational state on self-hosted Postgres (`CloudNativePG`) / SQLite (`Turso`/`rqlite`) / `Cloudflare R2`; treat Firestore Enterprise strictly as an optional GCP burst-tier or external-integration backend.

## 7. Related Catalog Articles (Cross-Links)

- [GCP Spanner Late-2026: Default Isolation, Parameterized Views, Queues & Direct Connectivity](./gcp-spanner-late-2026-default-isolation-parameterized-views-queues-and-direct-connectivity-2026.md)
- [GCP AlloyDB Omni 1.84 & Operator 1.82 vs. Turso and CockroachDB](./gcp-alloydb-omni-184-operator-182-vs-turso-and-cockroachdb-2026.md)
- [Cloudflare Durable Objects SQLite and R2 Iceberg](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
- [Cloudflare Workers VPC, Hyperdrive, and D1 Sessions Consistency](./cloudflare-workers-vpc-hyperdrive-and-d1-sessions-consistency-2026.md)
- [Turso 0.8.4 & Turso Cloud: MVCC, BEGIN CONCURRENT, Native Encryption & BYOK](./turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026.md)
- [PowerSync (2025–2026): SQLite-First Sync Streams, OPFS, Rust Client & Encryption](./powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md)

## 8. Primary References

1. Google Cloud — [Firestore editions overview](https://docs.cloud.google.com/firestore/native/docs/editions-overview)
2. Google Cloud — [Query interfaces overview (Core vs. Pipeline & Edition pricing/indexing)](https://docs.cloud.google.com/firestore/native/docs/query-data/understanding-core-pipelines)
3. Google Cloud — [Firestore release notes](https://docs.cloud.google.com/firestore/docs/release-notes)
4. Google Cloud — [Firestore with MongoDB compatibility release notes](https://docs.cloud.google.com/firestore/mongodb-compatibility/docs/release-notes)
5. Google Cloud — [Migrate from Standard edition to Enterprise edition](https://docs.cloud.google.com/firestore/native/docs/migrate-standard-to-enterprise)
6. Google Cloud Blog — [What's new with Google Data Cloud (2025)](https://cloud.google.com/blog/products/data-analytics/whats-new-with-google-data-cloud-2025)
