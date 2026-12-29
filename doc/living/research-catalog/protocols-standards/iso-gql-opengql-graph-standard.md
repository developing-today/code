---
slug: iso-gql-opengql-graph-standard
title: "ISO/IEC 39075 GQL (Graph Query Language) & OpenGQL Adoption Across Graph Databases"
category: protocols-standards
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-06-26"
related_items:
  - ../software-tools/surrealdb-33-iso-gql-pgwire-graph-2026.md
  - ../topics-concepts/graph-sharding-100m-to-1b.md
---

# ISO/IEC 39075 GQL (Graph Query Language) & OpenGQL Adoption Across Graph Databases

## Executive Summary

Published in **April 2024** as **ISO/IEC 39075:2024** alongside its relational sibling **SQL:2023 Part 16 (`SQL/PGQ`, ISO/IEC 9075-16:2023)**, **GQL (Graph Query Language)** is the first ISO international standard property-graph query language, synthesizing Cypher, G-CORE, and PGQL around a shared **Graph Pattern Matching Language (GPML)** ([Google Cloud Spanner Graph ISO Standards](https://docs.cloud.google.com/spanner/docs/graph/iso-standards), [Galaxy Graph DB 2026 Review](https://www.getgalaxy.io/articles/best-graph-databases-2026)). By late 2026, GQL has moved from paper spec to shipping production surfaces—including **Google Cloud Spanner Graph**, **SurrealDB `3.3.x`** (default-on ISO GQL over HTTP, RPC, MCP, and `pgwire`), **Neo4j `2026.04`**, **Microsoft Fabric Graph**, and **`DuckPGQ`** on DuckDB (`SQL/PGQ`). Yet a December 2026 empirical conformance study ([arXiv:2609.23032v2](https://arxiv.org/html/2609.23032v2)) demonstrates that **real-world GQL dialects still diverge sharply on path restrictors, selectors, and graph-type DDL**, making a strict, explicitly tested portable subset essential for `id`'s graph query layer (`id-graph-v1`).

## Standard Architecture, History & Semantics

### 1. Shared GPML Core (`ISO/IEC 39075` & `SQL/PGQ`)

- **Graph Pattern Matching Language (GPML)**: Both GQL and `SQL/PGQ` share the same visual ASCII-art node/edge pattern syntax (`(a:Person)-[e:KNOWS]->(b:Person)`), quantified path patterns (`->{1,5}`, `->+`), and formal match-mode/path-mode semantics ([arXiv:2609.23032v2](https://arxiv.org/html/2609.23032v2), [Spanner Graph ISO Standards](https://docs.cloud.google.com/spanner/docs/graph/iso-standards)).
- **Finiteness Rule for Unbounded Quantifiers**: ISO/IEC 39075 Section 5 mandates that every unbounded quantifier ($u = \infty$) MUST sit inside a non-walk path restrictor (such as `TRAIL`, `ACYCLIC`, or `SIMPLE`) or a finite path selector (such as `ANY SHORTEST` or `SHORTEST k`) so result multisets are mathematically guaranteed to terminate ([arXiv:2609.23032v2](https://arxiv.org/html/2609.23032v2)).
- **Linear Query Composition**: Unlike SQL's nested subqueries, GQL supports linearly composable statement chains (`MATCH ... FILTER ... LET ... NEXT MATCH ... RETURN ...`), improving readability for multi-hop traversals and pipeline-style transformations.
- **Graph Types (`GG01` Open vs. `GG02` Closed)**: GQL defines both open-schema graphs (`GG01`) and strictly typed closed-schema graph types (`GG02`), though engines vary in how they expose DDL (e.g., Spanner Graph uses `CREATE PROPERTY GRAPH` mapped closely to `GG02` rather than `CREATE GRAPH TYPE`) ([Spanner Graph ISO Standards](https://docs.cloud.google.com/spanner/docs/graph/iso-standards)).

## Late-2026 Conformance & Wire-Protocol Matrix

| Engine (Late 2026)                | ISO GQL / SQL/PGQ Surface                      | Conformance Posture (Dec 2026)                                                                                            | Wire Protocol & Parameterization                                           | Licensing / Deployment                               |
| :-------------------------------- | :--------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------- | :--------------------------------------------------- |
| **Google Cloud Spanner Graph**    | Native ISO GQL + `SQL/PGQ`                     | **Zero silent divergences** (`D=0`) in Dec 2026 study; explicitly rejects unsupported restrictor–selector combos (`R=24`) | gRPC / GoogleSQL parameterized bindings                                    | Managed cloud (Enterprise / Enterprise Plus)         |
| **SurrealDB `3.3.0`–`3.3.4`**     | Default ISO GQL + SurrealQL                    | Default-on across HTTP `/gql`, RPC, MCP, and `pgwire`; rapid patch cadence (`3.3.1`–`3.3.4`)                              | HTTP, WebSocket RPC, **PostgreSQL `pgwire`**, stateless MCP (`2026-07-28`) | BSL (embedded Rust, self-hosted, SurrealDB Earth)    |
| **Neo4j `2026.04` / Infinigraph** | Hybrid Cypher / GQL (`CYPHER` + GQL alignment) | Deepest ecosystem; working toward full GQL conformance from Cypher heritage                                               | Bolt binary protocol (typed nodes/edges/paths + strict `$param` bindings)  | GPLv3 Community; commercial Enterprise / Infinigraph |
| **`DuckPGQ` (DuckDB `1.4.1`)**    | `SQL/PGQ` (`ISO/IEC 9075-16`)                  | Analytical SQL-embedded GPML over columnar tables                                                                         | In-process C/Rust API / Arrow / DuckDB parameterized queries               | MIT (embedded / Wasm)                                |

### Wire Protocol & Parameterization Trade-offs (`pgwire` vs. Bolt vs. gRPC)

- **`pgwire` (SurrealDB `3.3+`)**: Lets any standard PostgreSQL driver (`sqlx`, `tokio-postgres`, `psycopg`) run ISO GQL queries using standard PostgreSQL extended-query parameter binding (`$1`, `$2`), preventing query injection without custom drivers. Trade-off: `pgwire` has no native `Path` or `Edge` wire OID, so engines serialize graph paths as JSON/JSONB or composite records over the wire.
- **gRPC / Bolt**: Typed binary protocols (Spanner gRPC, Neo4j Bolt) preserve first-class node/edge/path structs natively and enforce server-side parameter substitution, at the cost of engine-specific client SDKs.

## Trade-offs, Failure Modes & Cross-Platform / Wasm / Android Implications

1. **Silent Semantic Divergence Across Engines**: The December 2026 cross-engine evaluation across 13 releases (`1,092` test cells) showed that engines disagree subtly on default match modes (walk vs. trail vs. edge-isomorphic), `SHORTEST` tie-breaking, and restrictor–selector interactions ([arXiv:2609.23032v2](https://arxiv.org/html/2609.23032v2)). Portable queries MUST spell out path modes (`TRAIL`, `ACYCLIC`, `ANY SHORTEST`) explicitly rather than relying on engine defaults, and engines should fail closed (like Spanner Graph) rather than silently altering semantics.
2. **Ecosystem Consolidation & Vendor Lock-In**: In October 2025, Apple agreed to acquire Kuzu and the Kuzu repository was archived; in June 2026, Neo4j acquired GraphAware ([Galaxy Graph DB 2026 Review](https://www.getgalaxy.io/articles/best-graph-databases-2026)). Standardizing application queries on a strict ISO GQL / `SQL/PGQ` core directly hedges against single-vendor archival or license pivots (such as BSL or GPLv3 sharding gates).
3. **Sharding & Scale Reality**: Query language standardization does not solve distributed graph partitioning; crossing 100M–1B edges still hits multi-hop cross-shard fan-out bottlenecks (see [Graph Sharding 100M to 1B](../topics-concepts/graph-sharding-100m-to-1b.md)).
4. **Cross-Platform, Wasm & Android Implications**: A small Rust GQL parser/planner targeting a clean GPML subset compiles cleanly to `wasm32-unknown-unknown` and Android ARM64 (running in-process over local SQLite/DuckDB/indexed edge tables), whereas full server-side engines require network round-trips or heavy native footprints.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id` (`id-graph-v1` Knowledge Graph & Agent Memory)**: Adopting a **strict, fail-closed ISO GQL subset**—specifically `MATCH` patterns with explicit `TRAIL`/`ACYCLIC`/`ANY SHORTEST` restrictors, `FILTER`, `RETURN`, and `$param` bindings—gives `id` portable graph queries that map cleanly onto local SQLite/DuckDB (`SQL/PGQ`-style) in-process on desktop/Android/Wasm, while remaining compatible with SurrealDB `3.3.4+` or Spanner Graph if scaled out later (see [SurrealDB 3.2–3.3 Deep Dive](../software-tools/surrealdb-33-iso-gql-pgwire-graph-2026.md)).
- **`Launchpad` & `Super`**: Represent dependency graphs, Nix closure graphs, and workspace asset links using a GQL-compatible property-graph schema so tooling queries stay human-readable and vendor-neutral.
- **`Fleet`**: Keep control-plane topology queries in a bounded-depth GQL/SQL/PGQ subset (always enforcing explicit hop bounds `->{1,4}` or `ANY SHORTEST`) to prevent runaway recursive traversals on production state.

## Epistemic Separation

### Verified Facts

- `ISO/IEC 39075:2024` (GQL, published April 2024) and `ISO/IEC 9075-16:2023` (`SQL/PGQ`, 2023) share the Graph Pattern Matching Language (GPML); ISO/IEC 39075 Section 5 requires unbounded quantifiers to be scoped by a non-walk restrictor or finite selector ([Spanner Graph ISO Standards](https://docs.cloud.google.com/spanner/docs/graph/iso-standards), [arXiv:2609.23032v2](https://arxiv.org/html/2609.23032v2)).
- Google Cloud Spanner Graph implements GQL + `SQL/PGQ` with `CREATE PROPERTY GRAPH` (`GG02`-aligned) and achieved zero silent divergences (`D=0`, explicitly rejecting 24 unsupported combinations) in the Dec 2026 empirical evaluation ([Spanner Graph ISO Standards](https://docs.cloud.google.com/spanner/docs/graph/iso-standards), [arXiv:2609.23032v2](https://arxiv.org/html/2609.23032v2)).
- SurrealDB `3.3.0` (Sep 24, 2026) through `3.3.4` (Oct 2026) enabled ISO GQL by default across HTTP, RPC, MCP, and its PostgreSQL wire-protocol listener ([SurrealDB Changelog](https://surrealdb.com/changelog/surrealdb), [SurrealDB 3.3 Release Notes](https://surrealdb.com/releases/3.3)).

### Vendor / Analyst Claims

- Vendors pitch GQL + GraphRAG as drop-in portability across cloud and embedded graph engines; market analysts note that vendor speed multiples rarely transfer across different graph shapes and recommend LDBC Social Network Benchmark testing ([Galaxy Graph DB 2026 Review](https://www.getgalaxy.io/articles/best-graph-databases-2026)).

### Speculation & Open Questions

- Whether `id-graph-v1` should implement a tiny in-house Rust GPML-to-SQLite recursive CTE compiler or embed `DuckPGQ` depends on binary-size budgets for Android/Wasm builds and needs a prototype benchmark.

## Primary Citations

- [Google Cloud Docs — Spanner Graph and ISO Standards (`ISO/IEC 39075:2024` & `SQL/PGQ`)](https://docs.cloud.google.com/spanner/docs/graph/iso-standards)
- [arXiv:2609.23032v2 — _Same Pattern, Different Answer_: Empirical ISO GQL & SQL/PGQ Conformance Study (Dec 17, 2026)](https://arxiv.org/html/2609.23032v2)
- [SurrealDB — `3.3` Release Notes (Default ISO GQL & `pgwire`)](https://surrealdb.com/releases/3.3)
- [SurrealDB — Official Database Changelog (`3.2.0`–`3.3.4`)](https://surrealdb.com/changelog/surrealdb)
- [Galaxy — Best Graph Databases 2026 Compared by Job and Price (Dec 6, 2026)](https://www.getgalaxy.io/articles/best-graph-databases-2026)
