---
slug: spanner-graph-algorithms-iso-gql-and-bigquery-graph-ga-2026
title: "Spanner Graph Algorithms (Jun 2026), ISO GQL (ISO/IEC 39075) & BigQuery Graph GA (Aug 2026): Unified Relational + Graph Without ETL"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - spanner-graph-vs-local-property-graph-for-id-and-atlas.md
  - cockroachdb-v26-1-to-v26-4-fips-140-3-ttl-index-triggers-2026.md
---

# `Spanner Graph` Algorithms (Jun 2026), `ISO GQL` (`ISO/IEC 39075`) & `BigQuery Graph` GA (Aug 2026): Unified Relational + Graph Without ETL

## Summary

In 2026, Google Cloud closed the operational-vs-analytical graph gap: **`Spanner Graph` Algorithms** (June 2, 2026) lets developers invoke `ModularityClustering` and `PageRank` directly inside **`ISO GQL` (`ISO/IEC 39075`)** queries on isolated Data Boost compute and write results straight back into Spanner tables, while **`BigQuery Graph`** reached GA (August 31, 2026; on-demand pricing November 6, 2026) for global batch graph analytics over existing tables—at the same time the standalone graph market consolidated sharply (Apple acquired and archived embedded `Kuzu` in October 2025; Neo4j launched sharded `Infinigraph` in September 2025 and acquired `GraphAware` in June 2026).

## Architecture & Evolution

- **`Spanner Graph` (`99.999%` SLA, Multi-Shard External Consistency)**:
  - Maps existing relational Spanner tables declaratively into nodes and edges (`CREATE PROPERTY GRAPH`), combining SQL + ISO GQL + full-text + vector search in one strongly consistent engine (preventing dangling edges).
  - **In-Database Graph Algorithms (Jun 2, 2026)**: Runs `ModularityClustering` and `PageRank` on dedicated **Data Boost** compute (near-zero transactional impact on live OLTP) and writes scores directly back via `EXPORT DATA OPTIONS(format='CLOUD_SPANNER')`.
- **`Spanner Graph` vs. `BigQuery Graph` (GA Aug 31, 2026)**:
  - Both share the property-graph schema and `ISO GQL` + `SQL/PGQ` query interface, but split by workload: **`Spanner Graph`** serves millisecond k-hop operational queries while **`BigQuery Graph`** analyzes global patterns in batch (with on-demand pricing added Nov 6, 2026).

## Design Trade-Offs & Failure Modes

- **`ISO GQL` Default `WALK` Path Mode Trap**: By default, GQL `WALK` permits revisiting the same node or traversing the same edge multiple times (e.g., bouncing back and forth across one transfer in a 3-hop pattern) unless queries explicitly constrain path mode.
- **Embedded Graph Consolidation Risk**: Apple's October 2025 acquisition and archiving of `Kuzu` removed a leading embedded property-graph option, increasing the importance of SQLite/relational-backed or portable ISO GQL designs for local-first apps.
- **Unverified Vendor Multiples**: BigQuery Graph's GA claim of `2x` faster GQL / `100x` faster undirected traversal vs. preview cites no public benchmark methodology; evaluate with LDBC Social Network Benchmark (Interactive/BI) on your own graph shape.

## Cross-Platform, Wasm & Android Implications

- `Spanner Graph` is cloud-hosted GCP infrastructure (relevant for Drew's Google AI Ultra GCP credits), whereas local/Android/Wasm clients require a local relational or embedded graph layer that syncs cleanly with server-side graph views.

## Concrete Relevance to `developing-today/code`

- **`id` & `Atlas`**: Evaluate **[`Spanner Graph` (`ISO GQL`) vs. local embedded graph engines (post-`Kuzu` archive) for `id` & `Atlas`](spanner-graph-vs-local-property-graph-for-id-and-atlas.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `ISO/IEC 39075` (Apr 2024), `Spanner Graph` Algorithms announcement (Jun 2, 2026: `ModularityClustering`, `PageRank`, Data Boost isolation, `EXPORT DATA` writeback), `BigQuery Graph` GA (Aug 31, 2026) and on-demand pricing (Nov 6, 2026), GQL default `WALK` semantics, Apple acquiring/archiving `Kuzu` (Oct 2025), and Neo4j `Infinigraph` (Sep 2025) / `GraphAware` (Jun 2026) are verified from `cloud.google.com`, `getgalaxy.io` (Dec 6, 2026), and `alekseialeinikov.com` (Sep 2, 2026).
- **Vendor Claims**: BigQuery Graph's `2x` / `100x` speedups vs. preview lack published methodology.

## Primary Citations

- [Google Cloud Blog — Introducing `Spanner Graph` Algorithms (`ModularityClustering`, `PageRank`, Data Boost, Jun 2, 2026)](https://cloud.google.com/blog/products/databases/introducing-spanner-graph-algorithms)
- [Google Cloud — `Spanner Graph` Product Overview (`ISO GQL`, Vector & Full-Text Search)](https://cloud.google.com/products/spanner/graph)
- [Galaxy — Best Graph Databases 2026 (`ISO/IEC 39075`, `Kuzu` Archive, `Infinigraph`, Dec 6, 2026)](https://www.getgalaxy.io/articles/best-graph-databases-2026)
- [Aleksei Aleinikov — Graph vs. Relational 2026 (`BigQuery Graph` GA, `WALK` Mode Trap, Sep 2, 2026)](https://www.alekseialeinikov.com/en/blog/topics/data/do-you-need-a-graph-database-2026)

## Living Roc Host ABI Cross-Reference

Local property-graph and world-state workloads in `id` under `pkgs/id/` (contrasted with Spanner Graph / ISO GQL / BigQuery Graph) run over host platforms implementing the living Roc host ABI contracts audited at `6d603c2d3a69`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
