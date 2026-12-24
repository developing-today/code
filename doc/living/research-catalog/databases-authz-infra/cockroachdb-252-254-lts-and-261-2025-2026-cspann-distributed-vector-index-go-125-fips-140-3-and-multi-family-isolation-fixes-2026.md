---
slug: cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026
title: "CockroachDB v25.2/v25.4 LTS & v26.1 (2025–2026): C-SPANN Sharded Vector Indexing, Go 1.25 Native FIPS 140-3, Multi-Family READ COMMITTED Fixes & Support-Window Cadence"
category: databases-authz-infra
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - cockroachdb-lts-vs-innovation-and-cspann-vector-eval-for-super.md
  - google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md
---

# `CockroachDB` `v25.2`/`v25.4` LTS & `v26.1` (2025–2026): `C-SPANN` Sharded Vector Indexing, Go 1.25 Native FIPS 140-3, Multi-Family `READ COMMITTED` Fixes & Support-Window Cadence

## Summary

Across **`CockroachDB v25.2` LTS** (`v25.2.32`, Dec 16, 2026), **`v25.4` LTS** (`v25.4.24`, Dec 16, 2026), and **`v26.1`** (Feb 18, 2026; Innovation release EOL Aug 2, 2026), Cockroach Labs introduced **`C-SPANN`**—a coordinator-free, range-sharded persistent vector index supporting multi-tenant prefix partitioning—migrated FIPS readiness to **Go 1.25's native FIPS 140-3 cryptographic module** (dropping OpenSSL), and patched critical **multi-column-family `READ COMMITTED`/`REPEATABLE READ` index corruption** bugs and Go/HTTP security CVEs (`CVE-2025-61726`, `CVE-2025-61729`, `CVE-2026-39821`).

## Architecture & Key Capabilities

- **`C-SPANN` Distributed Vector Index (Jun 2025+)**:
  - Designed for CockroachDB's Raft range-sharded KV store: **no central coordinator**, **no massive in-memory HNSW graph warm-up** (critical for Serverless/scale-to-zero), minimal cross-node hops (`3` levels for `1M` vectors; `5` levels for `10B` vectors, root partition cacheable in RAM), and real-time incremental inserts/deletes without full index rebuilds.
  - **Prefix-Column Multi-Tenancy**: Supports prefix columns ("an index for every user/tenant") so semantic queries remain strictly isolated per owner while ranges split, merge, and rebalance automatically.
- **FIPS 140-3 & Correctness Hardening**:
  - `v26.1` replaced OpenSSL with **Go 1.25's native FIPS 140-3 module** ahead of FIPS 140-2's September 2026 Historical status.
  - `v25.2.32` & `v25.4.24` LTS fixed primary and secondary index corruption under `READ COMMITTED`/`REPEATABLE READ` on multi-column-family tables (`UPDATE`/`UPSERT`/`DELETE` races across families), `IMPORT INTO` invisible-row bugs, and view-owner privilege/RLS checks (`sql.auth.skip_underlying_view_privilege_checks.enabled`).

## Design Trade-Offs & Failure Modes

- **Short Innovation Release Lifecycles**: `v26.1` launched Feb 18, 2026 and reached **end-of-support August 2, 2026** (~6 months!). Production homelab/cloud clusters should stay on **LTS branches (`v25.2` / `v25.4`)** unless actively tracking rapid Innovation upgrades.
- **Backward-Compatible Security Defaults**: Some security fixes (e.g., enforcing underlying view-owner privileges) default to _preserving old behavior_ (`skip_underlying_view_privilege_checks = true`) until explicitly flipped by operators.

## Concrete Relevance to `developing-today/code`

- **Multi-Tenant SQL + Vector Consolidation**: Evaluate **[`CockroachDB` LTS (`v25.4+`) `C-SPANN` prefix-partitioned vectors vs. `Postgres` + `pgvector` for `Super` & `SpiceDB` datastores](cockroachdb-lts-vs-innovation-and-cspann-vector-eval-for-super.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `C-SPANN` architecture (`3` levels/`1M` vectors, `5` levels/`10B` vectors, prefix columns, range-sharded persistence), `v26.1` release (Feb 18, 2026), EOL (Aug 2, 2026), Go 1.25 native FIPS 140-3, `v25.2.32`/`v25.4.24` LTS (Dec 16, 2026), `READ COMMITTED` multi-family index corruption fixes, and `CVE-2025-61726`/`CVE-2025-61729`/`CVE-2026-39821` are verified directly from `cockroachlabs.com` and `docs.cockroachlabs.com`.
- **Vendor Claim**: `94%` index-size reduction and near-linear scaling in Cockroach Labs' `C-SPANN` blog post are vendor-reported figures; benchmark recall/latency on target embedding workloads before sizing.

## Primary Citations

- [Cockroach Labs Blog — Real-Time Indexing for Billions of Vectors (`C-SPANN`, Jun 23, 2025)](https://www.cockroachlabs.com/blog/cspann-real-time-indexing-billions-vectors/)
- [CockroachDB Docs — What's New in `v26.1` (Go 1.25 FIPS 140-3, EOL Aug 2, 2026)](https://docs.cockroachlabs.com/docs/releases/v26.1)
- [CockroachDB Docs — What's New in `v25.4` LTS (`v25.4.24`, Dec 16, 2026)](https://docs.cockroachlabs.com/docs/releases/v25.4)
- [CockroachDB Docs — What's New in `v25.2` LTS (`v25.2.32`, Dec 16, 2026)](https://docs.cockroachlabs.com/docs/releases/v25.2)
