---
slug: surrealdb-33-iso-gql-pgwire-graph-2026
title: "SurrealDB 3.2–3.3 (2026): Default ISO GQL, PostgreSQL Wire Listener, Bitmap Indexes, and Stateless MCP"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - ../protocols-standards/iso-gql-opengql-graph-standard.md
  - ../topics-concepts/graph-sharding-100m-to-1b.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# SurrealDB 3.2–3.3 (2026): Default ISO GQL, PostgreSQL Wire Listener, Bitmap Indexes, and Stateless MCP

## Summary

Across **SurrealDB 3.2** (July 2026) and **3.3.0–3.3.4** (September–October 2026, with `4.0` emerging in late 2026), SurrealDB converged multi-model document, vector, and graph querying around **default-enabled [ISO GQL (Cypher / OpenGQL)](../protocols-standards/iso-gql-opengql-graph-standard.md)**, a **PostgreSQL wire-protocol listener**, **bitmap index intersection** for filtered and vector queries, **streaming result execution**, **automatic in-place minor-upgrade data migrations**, and **stateless MCP (`2026-07-28`)** support.

## Architecture & Evolution

- **Default ISO GQL & Multi-Surface Access (`3.2` -> `3.3`)**: After debuting experimental OpenGQL in `3.2.0` (Jul 2, 2026), `3.3.x` promoted ISO GQL to default-on (no `--allow-experimental` flag required) across `/gql`, RPC, MCP, and the new **PostgreSQL wire-protocol listener** (`3.3.0`), allowing standard Postgres clients to execute both SurrealQL and ISO GQL queries.
- **Graph & Index Engine Upgrades (`3.3.0`–`3.3.4`)**:
  - Reworked graph engine with faster traversals and new relation types, plus **bitmap index combination** so filtered and vector queries read far fewer records.
  - Windowed internal document-ID reservation eliminates one commit per record during bulk indexed inserts and index builds; `COUNT` indexes aggregate per transaction and trigger immediate compaction; `INFO FOR INDEX` exposes compaction backlog directly.
  - Added vector functions (`vector::sum` aggregate for centroids, `vector::distance::mahalanobis`, `vector::similarity::spearman`).
- **Operational & Security Hardening**:
  - **Automatic Data Migrations**: Datastores record schema/format versions and apply in-place migrations on minor-version startup without export/import.
  - **Transport Guardrails**: `--query-timeout` is enforced at the HTTP/RPC transport layer (returning HTTP `504 Gateway Timeout` even if a query never hits a checkpoint); `api::req::max_body` rejects oversized payloads with `413` before decoding; `/signin` and `/signup` support per-IP rate limiting (`429` + `Retry-After`).
  - **Kubernetes / Cloud Probes & Stateless MCP**: Slow startups bind HTTP early so `/health` responds while `/ready` stays false and query endpoints return `503` + `Retry-After`. The MCP server implements the stateless `2026-07-28` revision with per-call namespace/database arguments.

## Design Trade-Offs & Failure Modes

- **Rapid Release Velocity & Patch Churn**: The `3.3` line shipped 9 patch releases in quick succession (`3.3.1` patched a high-severity capability bypass and array-index/vector-index record-loss bugs; `3.3.4` patched decimal/regex filter bugs and updated `wasmtime`/`wasmtime-wasi` for `RUSTSEC-2026-0314` and `RUSTSEC-2026-0316`). Production users must track security advisories closely and pin tested patch releases.
- **Multi-Model Breadth vs. Specialized Engines**: Combining document, graph, vector, auth, and Wasm extensions (`Surrealism`) in one engine cuts service sprawl for agent memory and prototypes, but specialized graph engines or multi-shard SQL/KV stores remain more battle-tested at 100M+ edge scale (see [Graph Sharding 100M to 1B](../topics-concepts/graph-sharding-100m-to-1b.md)).
- **Licensing**: SurrealDB uses BSL (Business Source License) rather than MIT/Apache-2.0, which constrains managed-service redistribution.

## Cross-Platform, Wasm & Android Implications

- SurrealDB is written in Rust, supports embedded/in-memory and edge deployments (including **SurrealDB Earth** serverless on Cloudflare), and embeds `wasmtime` (`Surrealism`) for custom Wasm functions—though Wasmtime dependency CVEs must be patched promptly.

## Concrete Relevance to `developing-today/code`

- **`id` / `atlas` Knowledge Graph & Agent Memory**: Default ISO GQL over `pgwire` + stateless MCP (`2026-07-28`) + bitmap-filtered vector search make SurrealDB `3.3.4+` an instructive reference for unified graph+vector agent memory, even if `id` prefers MIT-licensed [Turso](turso-rust-sqlite-mvcc-io-uring-2026.md) or custom graph indexing for core production state.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: SurrealDB `3.2.0` (Jul 2, 2026), `3.3.0`–`3.3.4` (Oct 13, 2026) features, default ISO GQL, PostgreSQL listener, bitmap index intersection, transport query timeouts, stateless MCP `2026-07-28`, and `RUSTSEC-2026-0314`/`0316` patches are documented in official SurrealDB release notes.
- **Open / Speculative**: Production stability and migration path of the newly announced `4.0` release line and `SurrealDB Earth` Cloudflare serverless runtime.

## Primary Citations

- [SurrealDB 3.3 Release Notes (Oct 13, 2026)](https://surrealdb.com/releases/3.3)
- [SurrealDB Official Database Changelog](https://surrealdb.com/changelog/surrealdb)
