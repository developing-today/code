# Feldera (DBSP Rust Incremental View Maintenance, 2025–2026): Auth0 FGA 7.1B+ Permissions Index, `mini-fga`, Scale-Out & S3 Checkpoints vs. SpiceDB Materialize, OpenFGA & RisingWave

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Captured**: 2026-12-27
- **Primary Platforms**: `fleet`, `atlas`, `super`, `id`, `launchpad`
- **Status**: Living Research Reference (`Refs #20785`)

## Executive Summary

**Feldera** is a Rust incremental view maintenance (IVM) engine built on the **DBSP** mathematical framework (VLDB 2023 Best Paper Award) that compiles standard SQL—including mutually recursive views (`DECLARE RECURSIVE VIEW`)—into streaming dataflow circuits backed by a shared-nothing **LSM-tree storage engine** using **`rkyv`** zero-copy serialization. Unlike in-memory-only streaming engines, Feldera treats RAM as a cache over local NVMe/SSD and object-store (S3/GCS/Azure) checkpoints, allowing a single node to maintain multi-terabyte state at low memory footprint.

Across late 2025 and 2026, Feldera emerged as a production-proven engine for **Zanzibar / ReBAC permission materialization** and AI-agent bulk authorization:

- **Auth0 FGA Permissions Index (Okta, Sep 18, 2026)**: A single Feldera pipeline running in an isolated Kubernetes pod incrementally maintained **4.5B+ directly assigned relations**, **5.4B+ derived relations**, and a **7.1B+ permissions index** with **`194.57 ms` average** (`5.46 s` max) end-to-end index update latency, **`58 GB` max RAM**, and **`11.8 TB` max storage**—solving RAG and Search-With-Permissions fan-out without read-time graph traversal ([Auth0 and Feldera: Incrementally Computing 7 Billion+ Permission Checks](https://www.feldera.com/blog/auth0-and-feldera-incrementally-computing-7-billion-permission-checks)).
- **`mini-fga` Reference Architecture (Dec 16, 2026)**: Open-source blueprint ([feldera/mini-fga](https://github.com/feldera/mini-fga)) compiling an OpenFGA modeling subset (including recursive views and `but not` exclusions) into Feldera SQL, streaming `SET`/`DEL` deltas over the Redis connector (for single-`MGET` RAG candidate checks) or Kafka, with **completion tokens** to synchronize freshness after tuple writes ([Build your own fine-grained authorization for AI agents with Feldera](https://www.feldera.com/blog/fine-grained-authorization-for-ai-agents)).
- **Feldera Scale-Out (Oct 20, 2026, Enterprise)**: Built atop Feldera **Transactions** (coordinated multi-pod start/commit and all-or-nothing checkpoints with cross-host resharding), cutting multi-TB historical backfill times in half via a single host-count setting and zero SQL changes ([Introducing Feldera Scale-Out](https://www.feldera.com/blog/feldera-scale-out)).
- **Licensing Boundary**: The core Rust engine is dual-licensed **`MIT OR Apache-2.0`** ([Feldera Cargo.toml](https://github.com/feldera/feldera/blob/main/Cargo.toml), [LICENSE](https://github.com/feldera/feldera/blob/main/LICENSE)), while multi-node Scale-Out and enterprise governance features sit under **Feldera Enterprise**.

For `developing-today/code`, Feldera fills a concrete gap between **SpiceDB Materialize** (purpose-built, commercial-leaning Zanzibar permission materialization) and **RisingWave** (distributed streaming SQL with Hummock LSM + Iceberg v3): an Apache/MIT Rust IVM engine that can run single-pod on `fleet` / Talos Linux to materialize recursive ReBAC graphs for `id`, `atlas`, and `launchpad` into Valkey/Redis without standing up a multi-node streaming cluster.

## 1. Architecture & Storage Engine (2025–2026)

### 1.1 DBSP Foundation & Recursive SQL

Feldera compiles SQL queries into incremental circuits grounded in **DBSP** (Database Stream Processor), which defines incrementalization over arbitrary relational operators—including joins, aggregations, windowing, and **fixed-point recursion**—by operating strictly on $Z$-set deltas (weighted multisets of insertions and deletions).

In 2026, Feldera expanded recursive SQL support to handle **mutually recursive views** and **dynamic FGA policy models**, where authorization rules themselves live in relational tables rather than requiring pipeline recompilation whenever a role or relation definition changes ([Fine-Grained Authorization with Recursive SQL](https://www.feldera.com/blog/fine-grained-authorization)). Formally, incremental convergence detection for recursive dataflow remains an active area of verification alongside Differential Dataflow ([Fixing the Fixpoint, arXiv:2610.00530](https://arxiv.org/html/2610.00530v1)).

```sql
-- Illustrative recursive group/folder expansion compiled by Feldera (Auth0 FGA / mini-fga pattern)
DECLARE RECURSIVE VIEW effective_member (user_id VARCHAR, group_id VARCHAR);

CREATE MATERIALIZED VIEW effective_member AS
  SELECT user_id, group_id FROM direct_membership
  UNION ALL
  SELECT em.user_id, gm.parent_group_id
  FROM effective_member AS em
  JOIN group_hierarchy AS gm ON em.group_id = gm.child_group_id;
```

### 1.2 Shared-Nothing LSM-Tree Storage, `rkyv` & Object-Store Checkpoints

Rather than keeping full operator state resident in DRAM, Feldera's Rust runtime persists operator traces in a **shared-nothing LSM-tree** serialized with **`rkyv`** (zero-copy deserialization), using available memory as an LRU/page cache over local NVMe/SSD ([Your streaming analytics needs more state than you think](https://www.feldera.com/blog/streaming-needs-storage)).

Key 2025–2026 platform milestones documented across 166 releases in 2025 and subsequent 2026 updates ([Feldera in 2025](https://www.feldera.com/blog/feldera-in-2025-building-the-future-of-incremental-compute)):

- **Fault-tolerant checkpointing & S3/GCS/Azure integration**: Pipelines checkpoint LSM state to object storage and resume cleanly across pod restarts or node replacements.
- **SQL & developer ergonomics**: Native `UUID` and unsigned integer types, lateral column aliasing, user-defined aggregates (UDAs), Prometheus/Grafana telemetry, the `fda` CLI, and an official Python SDK.
- **Scale-Out & Transactions (Oct 2026, Enterprise)**: Coordinates multi-pod transaction start/commit and atomic checkpoints with automatic cross-host resharding, targeting multi-TB historical backfills where single-host I/O or CPU saturates ([Introducing Feldera Scale-Out](https://www.feldera.com/blog/feldera-scale-out)).

## 2. Production ReBAC / Zanzibar Case Study: Auth0 FGA & `mini-fga`

### 2.1 Auth0 FGA Permissions Index (Sep 2026)

Okta's Auth0 FGA team built the **Permissions Index** (Early Access, modeled conceptually on Google Zanzibar's Leopard Index) on Feldera to solve the two hardest workloads for graph-based ReBAC engines: **RAG / AI-agent bulk permission filtering** and **Search-With-Permissions**. Standard read-time graph traversal cannot efficiently evaluate thousands of candidate documents per query; for example, OpenFGA's default `ListObjects` API stops at **1,000 objects or 3 seconds** ([Build your own fine-grained authorization for AI agents with Feldera](https://www.feldera.com/blog/fine-grained-authorization-for-ai-agents)).

Published production benchmark figures from a **single Feldera pipeline** (isolated Kubernetes pod) in the Auth0 FGA deployment ([Auth0 and Feldera](https://www.feldera.com/blog/auth0-and-feldera-incrementally-computing-7-billion-permission-checks)):

| Metric                          | Observed Production Value      | Architectural Significance                                |
| ------------------------------- | ------------------------------ | --------------------------------------------------------- |
| Directly assigned relations     | `4.5B+`                        | Base tuple table ingested into Feldera                    |
| Derived relations               | `5.4B+`                        | Recursively expanded transitive memberships               |
| Total permissions index size    | `7.1B+`                        | Materialized `(user, relation, object)` pairs             |
| End-to-end index update latency | `194.57 ms` avg / `5.46 s` max | Near-real-time delta propagation after tuple mutations    |
| Max used memory (RAM)           | `58 GB`                        | Confirms ~200:1 disk-to-RAM ratio via `rkyv`/LSM spilling |
| Max used storage (NVMe/disk)    | `11.8 TB`                      | Larger-than-RAM state on a single Kubernetes pod          |

To prevent stale reads from violating security invariants (the Zanzibar "new enemy" problem), Auth0 FGA annotates materialized outputs with **freshness markers**: hot-path checks query the precomputed index when its watermark is at or beyond the required consistency token, and transparently fall back to live FGA graph evaluation when an update is still in flight.

### 2.2 `mini-fga` Pattern for Valkey/Redis-Backed RAG Filtering

Released December 16, 2026, [`feldera/mini-fga`](https://github.com/feldera/mini-fga) packages this pattern into a self-hostable blueprint:

1. **Model compilation**: Translates a subset of the OpenFGA DSL—including recursive relations and `but not` set-difference exclusions—into Feldera SQL views.
2. **Tuple ingestion**: Accepts relationship tuple mutations over HTTP API (or CDC/Kafka).
3. **Incremental sink to Valkey/Redis**: Uses Feldera's Redis connector to emit minimal `SET` and `DEL` deltas per materialized `(user, relation, object)` key, allowing an AI agent or search service to filter a batch of RAG document candidates in a **single `MGET` round-trip**.
4. **Completion tokens**: Exposes pipeline progress tokens so callers know exactly when a tuple write has propagated into the index before serving subsequent reads.

## 3. Comparative Matrix: Feldera vs. SpiceDB Materialize, OpenFGA & RisingWave

| Dimension                           | Feldera (OSS + Enterprise)                                            | SpiceDB + Materialize                                                         | OpenFGA (Standalone)                                 | RisingWave (`v2.8`–`v3.2-rc.1`)                                  |
| ----------------------------------- | --------------------------------------------------------------------- | ----------------------------------------------------------------------------- | ---------------------------------------------------- | ---------------------------------------------------------------- |
| Core Engine                         | Rust DBSP IVM, shared-nothing `rkyv` LSM                              | Go Zanzibar engine + Materialize add-on                                       | Go ReBAC graph evaluator (PostgreSQL/MySQL/SQLite)   | Rust streaming SQL, Hummock S3 LSM + DataFusion                  |
| Recursion & ReBAC                   | Native `DECLARE RECURSIVE VIEW` + `but not` (`EXCEPT`)                | Native Zanzibar schema + precomputed Leopard-like index                       | Native OpenFGA DSL; read-time graph traversal        | Limited recursive IVM; optimized for streaming SQL/OLAP          |
| Bulk RAG / Search Filtering         | Single `MGET` via Redis/Valkey sink or Kafka delta stream             | Dedicated Materialize lookup APIs                                             | `ListObjects` caps at 1,000 objects / 3 s by default | SQL materialized views queried via Postgres wire protocol        |
| Larger-Than-RAM Footprint           | Proven `11.8 TB` state in `58 GB` RAM on 1 pod                        | Distributed datastore + Materialize cluster                                   | Bound by relational DB indexes & traversal fan-out   | Object-store-first Hummock LSM; multi-component cluster          |
| Multi-Node Scale-Out                | **Enterprise** (`Scale-Out` via Transactions, Oct 2026)               | Commercial / Enterprise Materialize                                           | Horizontal stateless API replicas over shared DB     | Open-source distributed compute + meta + compactor               |
| Core License                        | `MIT OR Apache-2.0` (core); Enterprise for Scale-Out                  | Apache-2.0 (SpiceDB core); commercial Materialize                             | Apache-2.0                                           | Apache-2.0 (open-core boundary for enterprise features)          |
| Best Fit in `developing-today/code` | Single-pod Rust IVM sidecar for `id`/`atlas` bulk AuthZ + Valkey sink | Primary source-of-truth ReBAC when full Zanzibar semantics & Check API needed | Lightweight ReBAC for smaller tenant graphs          | Multi-source streaming SQL pipelines & Iceberg v3 lakehouse sync |

## 4. Relevance & Integration Blueprint for `developing-today/code`

1. **Hybrid ReBAC + Precomputed Index (`id` + `atlas` + `fleet`)**: Keep **SpiceDB** or **OpenFGA** as the canonical authorization source of truth and policy DSL, while evaluating a single-pod **Feldera OSS (`MIT OR Apache-2.0`)** pipeline on Talos Linux / Kubernetes (`fleet`) to incrementally materialize high-fan-out permissions (for example, `atlas` search filtering and `launchpad` tenant/workspace visibility) into **Valkey 9.x** via the Redis connector.
2. **Freshness-Token Fallback Guardrail**: Mirror the Auth0 FGA / `mini-fga` freshness-token contract—never serve a permission denial or grant from the Valkey cache without verifying the Feldera completion token against the caller's latest mutation watermark, falling back to live SpiceDB/OpenFGA `Check` when the index lags beyond budget.
3. **Storage & Checkpoint Sizing on Homelab / `fleet`**: Because Feldera relies on local NVMe scratch space for LSM spilling plus S3-compatible object storage (Cloudflare R2 or MinIO/LINSTOR-backed bucket) for checkpoints, allocate a dedicated NVMe PVC (or local-path volume) per Feldera pod rather than network-attached block storage for the hot LSM directory, and reserve S3/R2 for asynchronous checkpoints.
4. **License & Scale-Out Gate**: Stay on single-pod Feldera OSS (`MIT OR Apache-2.0`) while working sets fit within a single NVMe-equipped node (Auth0's `11.8 TB` / `7.1B+` index proves single-pod headroom is substantial). Only consider Feldera Enterprise Scale-Out—or shift non-recursive streaming analytics to RisingWave—if historical backfill latency exceeds SLA on one host.

## 5. Cross-Links in `doc/living/research-catalog/databases-authz-infra/`

- [RisingWave v2.8–v3.2-rc.1 (2025–2026): Rust Streaming SQL, Hummock LSM, DataFusion & Iceberg v3](./risingwave-v28-to-v32-rc1-2025-2026-rust-streaming-sql-hummock-object-store-lsm-datafusion-iceberg-v3-open-core-boundary-and-vs-materialize-feldera-for-fleet-atlas-and-launchpad-2026.md)
- [AuthZed SpiceDB Materialize & OpenFGA AuthZEN (2026 Refresh)](./authzed-spicedb-materialize-and-openfga-authzen-2026-refresh.md)
- [SpiceDB 1.56.2 Security, Embedded Mode, Materialize GA & Spanner/CRDB Fixes (2026)](./spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026.md)
- [OpenFGA v2 Weighted Graph Check vs. SpiceDB Distributed Query Planner (2026)](./openfga-v2-weighted-graph-check-vs-spicedb-distributed-query-planner-2026.md)
- [Zanzibar / ReBAC Late 2026: SpiceDB 1.57.1, OpenFGA 1.22.1, Permify 1.7.6, Ory Keto & Postgres FDW](./zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md)
- [Valkey 8.1–9.2.2 (2025–2026): Forkless BGSAVE, Compressed Replication, B-Tree ZSETs & ACL Roles](./valkey-81-to-922-2025-2026-forkless-bgsave-compressed-replication-btree-zsets-acl-roles-and-sentinel-cves-2026.md)

## 6. Primary Sources

1. Tyler Nix (Okta) & Will Vedder, _[Auth0 and Feldera: Incrementally Computing 7 Billion+ Permission Checks](https://www.feldera.com/blog/auth0-and-feldera-incrementally-computing-7-billion-permission-checks)_, Feldera Blog, Sep 18, 2026.
2. Feldera Engineering, _[Build your own fine-grained authorization for AI agents with Feldera](https://www.feldera.com/blog/fine-grained-authorization-for-ai-agents)_ & [`feldera/mini-fga`](https://github.com/feldera/mini-fga), Dec 16, 2026.
3. Ben Pfaff, _[Introducing Feldera Scale-Out: Get to Real Time in Half the Time](https://www.feldera.com/blog/feldera-scale-out)_, Feldera Blog, Oct 20, 2026.
4. Leonid Ryzhyk, _[Fine-Grained Authorization with Recursive SQL](https://www.feldera.com/blog/fine-grained-authorization)_, Feldera Blog, Jun 2, 2026.
5. Lalith Suresh, _[Feldera in 2025: Building the Future of Incremental Compute](https://www.feldera.com/blog/feldera-in-2025-building-the-future-of-incremental-compute)_, Feldera Blog, Dec 19, 2025.
6. Feldera Engineering, _[Your streaming analytics needs more state than you think](https://www.feldera.com/blog/streaming-needs-storage)_, Feldera Blog, Jul 11, 2024.
7. Feldera Repository Licensing: [`feldera/feldera/Cargo.toml`](https://github.com/feldera/feldera/blob/main/Cargo.toml) & [`LICENSE`](https://github.com/feldera/feldera/blob/main/LICENSE) (`MIT OR Apache-2.0`).
8. _[Fixing the Fixpoint: A Formal Theory of Convergence Detection for Differential Dataflow](https://arxiv.org/html/2610.00530v1)_, arXiv:2610.00530, Sep 30, 2026.
