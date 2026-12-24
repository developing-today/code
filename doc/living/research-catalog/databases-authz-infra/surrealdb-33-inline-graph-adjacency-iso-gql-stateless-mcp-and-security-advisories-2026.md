# SurrealDB 3.1–3.3 (v3.3.0–v3.3.4, Late 2026): Adjacency-Inlined Graphs, Default ISO GQL, Stateless MCP & Multi-Tenant Advisories

- **Slug**: `surrealdb-33-inline-graph-adjacency-iso-gql-stateless-mcp-and-security-advisories-2026`
- **Category**: Multi-Model Graph/Vector Databases, ISO GQL & Multi-Tenant Security
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [SurrealDB v3.3.4 Tenant Isolation & Inline Graph Evaluation for Atlas Starter](./surrealdb-334-tenant-isolation-and-inline-graph-eval-for-atlas-starter.md)
  - [SurrealDB 3.0 to 4.0 (2026): Reworked Graph Engine, pgwire, Surrealism Rust/Wasm & SurrealKV](./surrealdb-30-to-40-2026-reworked-graph-engine-pgwire-surrealism-rust-wasm-extensions-surrealkv-and-correctness-tradeoffs-2026.md)
  - [SurrealKV & Surrealism Wasm Extension Audit for Atlas](./surrealkv-and-surrealism-wasm-extension-audit-for-atlas.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Between **May and October 2026**, **SurrealDB** shipped **`3.1.x`** (`3.1.6` Sep 1, 2026) through **`3.3.x`** (`3.3.0` Sep 24, 2026; `3.3.1` Oct 6, 2026; latest `3.3.4`), closing severe multi-tenant and storage-GC defects while dramatically re-architecting graph traversal locality ([SurrealDB 3.3.0 Release Notes](https://surrealdb.com/changelog/surrealdb/3.3.0), [SurrealDB 3.1 Releases](https://surrealdb.com/releases/3.1)). On the performance side, `3.3.0` introduces **`LIGHTWEIGHT` relations**, **`INLINE` edge fields**, and **`INLINE EDGES`/`INLINE REFERENCES`**, alongside **ISO GQL enabled by default** (over `/gql`, RPC, MCP, and PostgreSQL listener) and **stateless MCP (`2026-07-28`)**. On the reliability and security side, operators running `<= v3.2.4` must upgrade immediately to **`>= v3.3.1` (`v3.3.4`)** to remediate **Critical cross-tenant namespace/database bypasses** (`GHSA-vx2p-7hhm-wv62`, `GHSA-2v9j-645m-pcrq`, `GHSA-w5v9-jc5f-5rmc`), a `FETCH` record-user leak (`GHSA-3vw5-j55x-486h`), a `v3.3.1` capability bypass, and TiKV/memory MVCC garbage-collection leaks.

## 2. Key `v3.1`–`v3.3.4` Architectural & Security Changes

| Area | What Changed (`v3.1` → `v3.3.4`) | Practical Impact |
| --- | --- | --- |
| **Adjacency-Inlined Graph Storage (`3.3.0`)** | `LIGHTWEIGHT` relations (`in`/`out` only); `INLINE` edge fields (evaluates `->(likes WHERE score > 5)` without reading edge records); `INLINE EDGES` / `INLINE REFERENCES` (1 read instead of range scan for low-degree lookups) ([3.3.0 Notes](https://surrealdb.com/changelog/surrealdb/3.3.0)) | Cuts KV round-trips during multi-hop graph traversals on low-degree vertices |
| **Default ISO GQL & Vector Ops (`3.3.0`)** | ISO GQL enabled without `--allow-experimental` across `/gql`, RPC, MCP & PostgreSQL listener; `vector::sum` aggregate, `mahalanobis`, `spearman`; `ORDER BY` outside projection ([3.3.0 Notes](https://surrealdb.com/changelog/surrealdb/3.3.0)) | Unifies Cypher/GQL and vector centroid aggregation on one multi-model endpoint |
| **Operations, MCP & Upgrades (`3.1`–`3.3`)** | First-party `surreal mcp` (stdio + `/mcp`, stateless `2026-07-28` revision with per-call `ns`/`db`); unified OpenTelemetry pipeline; automatic in-place data migrations on upgrade; transport-enforced `--query-timeout` (HTTP `504`); `/health` vs. `/ready` `503` slow-start probes; `/signin` rate limiting (`429`) ([3.1](https://surrealdb.com/releases/3.1), [3.3.0](https://surrealdb.com/changelog/surrealdb/3.3.0)) | Production-grade Kubernetes readiness probes, wall-clock query cancellation, and zero-export minor upgrades |
| **Storage MVCC GC Fixes (`3.1.6`)** | Fixed **TiKV MVCC GC** retaining versions ~**1000x longer** than configured (microsecond vs. millisecond TSO bug) and panicking on `VERSION` queries; wired background GC worker on default memory backend to stop unbounded dirty-key growth ([3.1 Notes](https://surrealdb.com/releases/3.1)) | Eliminates silent storage bloat on TiKV and OOM creep on in-memory test/edge instances |
| **Critical Security Advisories (`3.3.0`–`3.3.1`)** | Fixed **Critical** cross-tenant access via `USE` or `Surreal-NS`/`Surreal-DB` headers (`GHSA-vx2p-7hhm-wv62`, `GHSA-2v9j-645m-pcrq`, `GHSA-w5v9-jc5f-5rmc`), Moderate `FETCH` cross-tenant read (`GHSA-3vw5-j55x-486h`), and `v3.3.1` high-severity capability bypass + vector index shared-key loss ([3.3.0 Notes](https://surrealdb.com/changelog/surrealdb/3.3.0)) | **Hard floor `>= v3.3.4`** for any multi-tenant deployment |

## 3. Trade-Offs & Failure Modes

- **Multi-Tenant Security Velocity**: The cluster of Critical cross-tenant advisories fixed in `3.3.0` and the high-severity capability bypass fixed in `3.3.1` reinforces that SurrealDB's internal multi-tenant header/namespace isolation should be paired with strict network/authZ boundaries (e.g., SpiceDB + dedicated databases or proxy-enforced tenant headers) rather than trusted blindly for hostile multi-tenancy.
- **Inline Adjacency Write Amplification**: Using `INLINE EDGES` / `INLINE REFERENCES` accelerates low-degree vertex reads (single read vs. range scan), but supernodes (high-degree vertices) will suffer write amplification if inlined indiscriminately—reserve inlining strictly for bounded-degree relations.

## 4. Concrete Relevance to `developing-today/code` (`atlas` & `fleet`)

- **Pin `>= v3.3.4` & Test `LIGHTWEIGHT`/`INLINE` Graphs**: Any `atlas` evaluation of SurrealDB (including Surrealism Wasm plugins and SurrealDB's upcoming Cloudflare **Earth** serverless offering) must use **`>= v3.3.4`**, benchmark `LIGHTWEIGHT` + `INLINE` edge schemas against LadybugDB/HelixDB, and enable `--query-timeout` + `api::req::max_body`.

## 5. Verification & Epistemic Notes

- **Verified Facts**: SurrealDB `3.1.0`/`3.1.6` (Sep 1, 2026) first-party `surreal mcp`, unified OpenTelemetry, TiKV ~1000x MVCC GC microsecond/millisecond fix, memory backend GC worker, GraphQL string-coercion fix; and `3.3.0` (Sep 24, 2026) / `3.3.1` (Oct 6, 2026) / `3.3.4` features (`LIGHTWEIGHT`, `INLINE` fields/edges/references, default ISO GQL, automatic data migrations, stateless MCP `2026-07-28`, `--query-timeout` 504, `/health` vs `/ready` 503, `GHSA-vx2p-7hhm-wv62`, `GHSA-2v9j-645m-pcrq`, `GHSA-w5v9-jc5f-5rmc`, `GHSA-3vw5-j55x-486h`, and `3.3.1` capability bypass & vector shared-key fix) are verified directly from `surrealdb.com`.
