---
slug: cockroachdb-26-cspann-distributed-sql-rls
title: "CockroachDB v26.2–v26.4: C-SPANN Distributed Vector Indexing, RLS, and Multi-Region Operations"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - ../topics-concepts/cspann-distributed-vector-indexing.md
  - ../topics-concepts/graph-sharding-100m-to-1b.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
  - ../crosscutting/declarative-cf-turso-deploy.md
  - turso-libsql.md
  - cozystack-16-talos-115-blockstor-private-cloud.md
---

# CockroachDB v26.2–v26.4: C-SPANN Distributed Vector Indexing, RLS, and Multi-Region Operations

## Summary

CockroachDB's 2025–2026 release arc (`v25.2` through `v26.4.3`, December 16, 2026) closes several long-standing operational and PostgreSQL-compatibility gaps for multi-region distributed SQL workloads: **C-SPANN** sharding-compatible distributed vector indexing on Pebble/Raft key-value ranges, **Row-Level Security (RLS)** with `security_invoker` views, **annual skip-level upgrades** (`v26.4` -> `v27.4`), **statement-level triggers** with transition tables, **index-accelerated Row-Level TTL**, and **Logical Data Replication (LDR)** privilege-boundary hardening.

## Architecture & Evolution

- **Storage & Consensus Foundation**: CockroachDB maps SQL tables and secondary indexes onto sorted key-value ranges stored in **Pebble** (an LSM-tree engine written in Go) and replicated via multi-Raft groups. Every range can split, merge, and rebalance independently across localities.
- **C-SPANN Vector Indexing (`v25.2+`)**: Unlike HNSW graphs that require large in-memory index structures and long node warm-ups, CockroachDB's **C-SPANN** algorithm organizes embeddings into a shallow hierarchical partition tree mapped directly onto KV ranges (3 levels for 1M vectors; 5 levels for 10B vectors), with optional quantization reducing index footprint by up to 94% (vendor claim) and prefix-column partitioning for strict per-tenant isolation. See [C-SPANN Distributed Vector Indexing](../topics-concepts/cspann-distributed-vector-indexing.md).
- **Release Cadence & Upgrade Ergonomics (`v26.2`–`v26.4`)**:
  - **v26.2 LTS** (Apr 27, 2026; latest `v26.2.15` Dec 16, 2026): Enforces view-owner privileges and RLS policies on underlying tables by default, adds PostgreSQL-compatible `CREATE VIEW ... WITH (security_invoker)`, introduces canary table statistics (`sql.stats.canary_fraction` + `canary_stats_mode`), adds `ALTER TABLE ENABLE/DISABLE TRIGGER`, and adds `skip_unique_checks` for `REGIONAL BY ROW` indexes when applications guarantee uniqueness (e.g., UUIDs).
  - **v26.3 Innovation** (Aug 19, 2026; latest `v26.3.7` Dec 3, 2026): Adds PostgreSQL-compatible `DOMAIN` types, `pg_dump` schema export GA, `SENSITIVE_ACCESS` auditing for `CONFIGURE ZONE`, and fixes privilege-escalation bugs in the declarative schema changer and LDR writer sessions.
  - **v26.4** (Oct 26, 2026; latest `v26.4.3` Dec 16, 2026): Introduces **annual skip-level upgrades** between `.4` releases (`v26.4` -> `v27.4`), statement-level triggers (`FOR EACH STATEMENT` with `REFERENCING OLD TABLE AS` / `NEW TABLE AS`), online `ALTER COLUMN ... SET DATA TYPE` on secondary-indexed columns, online fast encrypted restore (`WITH EXPERIMENTAL COPY`), locality-constrained `IMPORT INTO ... WITH execution_locality`, and automatic secondary-index scans for Row-Level TTL (`sql.ttl.index_scan.auto_max_expired_fraction`, default `0.05`).

## Design Trade-Offs & Failure Modes

- **Multi-Region Latency vs. Survival Goals**: `REGIONAL BY ROW` tables pin home-region Raft leaseholders near users, keeping local reads/writes fast while paying cross-region consensus RTT only when crossing locality boundaries. Enabling `skip_unique_checks` removes cross-partition uniqueness round-trips on `REGIONAL BY ROW` indexes, but **silently permits duplicate keys** if the application fails to generate globally unique IDs; `INSPECT` now validates `REGIONAL BY ROW` uniqueness asynchronously.
- **View & LDR Privilege Boundaries**: Prior to `v26.2`/`v26.3`, views did not re-check owner privileges on underlying tables and LDR internal writer sessions ran with node-level privileges. Upgrading clusters that relied on implicit view-privilege bypass must either grant underlying table access to view owners, opt into `security_invoker`, or temporarily set `sql.auth.skip_underlying_view_privilege_checks.enabled = true`.
- **TTL Scan Amplification**: On large append-mostly tables where `<5%` of rows are expired, full primary-key scans waste I/O. The `v26.4` secondary-index TTL scan path cuts I/O dramatically, but requires an index on the expiration column and can still fall back to primary scans when expired-row density exceeds `auto_max_expired_fraction`.
- **Licensing vs. Pure OSS**: CockroachDB remains source-available under CockroachDB Software License (CSL) / enterprise terms rather than OSI-approved open source—an important boundary when comparing against PostgreSQL, [Turso / libSQL](turso-libsql.md), or self-hosted SQLite/WAL setups.

## Benchmarks & Performance Signals

- **Vendor-Reported (`v25.2`–`v26.4`)**: Cockroach Labs reported 50%+ throughput gains in `v25.2` (before buffered writes), up to 4x faster backup restores, and 94% vector index size reduction with C-SPANN quantization. Independent third-party benchmarks comparing `v26.4` C-SPANN recall/latency against AlloyDB ScaNN and `pgvector` HNSW remain sparse and should be measured on target workloads.

## Cross-Platform, Wasm & Android Implications

- CockroachDB is a server-side Go/C++ binary (Linux/macOS; not a Wasm or embedded mobile engine). Clients connect over the standard PostgreSQL wire protocol (`pgwire`), making it straightforward to reach from Rust (`tokio-postgres`/`sqlx`), Roc host platforms, Cloudflare Workers (via Hyperdrive/TCP sockets), or Android backends—while local-first/offline mobile state still belongs in SQLite/libSQL or CRDTs paired with async sync.

## Concrete Relevance to `developing-today/code`

- **`fleet` / `atlas` / `super`**: Multi-region `REGIONAL BY ROW` + `security_invoker` RLS provides a strong template for jurisdiction-pinned tenant isolation (see [Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)) and single-engine relational + vector retrieval without operating a separate vector database.
- **Homelab / Bare-Metal (`Cozystack` / `Talos`)**: CockroachDB's locality-aware `IMPORT INTO` and annual `.4` skip-level upgrades reduce maintenance toil if deployed as a stateful workload on [Cozystack + Talos Linux](cozystack-16-talos-115-blockstor-private-cloud.md) backed by replicated LINSTOR/Blockstor volumes.
- **Edge Contrast**: For low-cost edge-first workloads (`id`, `launchpad`), [Turso / libSQL](turso-libsql.md) and [Declarative CF + Turso Deploy](../crosscutting/declarative-cf-turso-deploy.md) remain dramatically lighter than running a 3+ node CockroachDB cluster; CockroachDB only wins when multi-region serializable writes or large multi-shard scale justify the operational footprint.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `v26.2.15` LTS (Dec 16, 2026), `v26.3.7` (Dec 3, 2026), and `v26.4.3` (Dec 16, 2026) release notes, `security_invoker` views, `DOMAIN` types, skip-level `.4` upgrades, statement-level triggers, TTL secondary-index scan, and LDR privilege fixes are documented in official CockroachDB release notes.
- **Vendor Claims**: 50% throughput improvement, 4x restore speedup, and 94% C-SPANN index size reduction are Cockroach Labs blog/release claims.
- **Open / Speculative**: Head-to-head tail-latency and recall@10 of `v26.4` C-SPANN under high concurrent multi-tenant writes vs. AlloyDB ScaNN and Spanner Graph.

## Primary Citations

- [What's New in CockroachDB v26.4](https://docs.cockroachlabs.com/docs/releases/v26.4)
- [What's New in CockroachDB v26.3](https://docs.cockroachlabs.com/docs/releases/v26.3)
- [What's New in CockroachDB v26.2](https://docs.cockroachlabs.com/docs/releases/v26.2)
- [Real-Time Indexing for Billions of Vectors with CockroachDB (C-SPANN)](https://www.cockroachlabs.com/blog/cspann-real-time-indexing-billions-vectors/)
- [CockroachDB v25.2 Release Highlights](https://www.cockroachlabs.com/blog/cockroachdb-252-performance-vector-indexing/)
