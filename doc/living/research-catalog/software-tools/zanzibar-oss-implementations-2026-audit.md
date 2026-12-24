# Zanzibar-Style OSS Implementations (Late-2026 Audit): SpiceDB, OpenFGA, Permify, Keto & Topaz

- **Slug**: `zanzibar-oss-implementations-2026-audit`
- **Category**: `software-tools`
- **Lane**: `lane-4 (databases-authz-infra)`
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Related Items**:
  - [SpiceDB `zed mcp` & Agent Tool AuthZ](./spicedb-zed-mcp-agent-authz.md)
  - [Security Fail-Closed & Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)
  - [Graph Sharding (100M to 1B+)](../topics-concepts/graph-sharding-100m-to-1b.md)
  - [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md)
  - [MCPx](../software-tools/mcpx.md)

## 1. Executive Summary & Governance Shifts (2025–2026)

By late 2026, selecting a Google Zanzibar-style Relationship-Based Access Control (ReBAC) engine is governed as much by **license stability, foundation stewardship, and New Enemy consistency semantics** as by raw check throughput. Three major ecosystem shifts verified as of November 2026 reshape risk profiles:

1. **OpenFGA Graduated to CNCF Incubating**: The CNCF TOC voted OpenFGA to Incubating on October 28, 2025 (announced November 11, 2025), making it the **only** Zanzibar-style implementation under neutral foundation governance (Apache-2.0) insulated from single-vendor exit.
2. **Vendor Consolidation & License Churn**: **Aserto** shut down its SaaS on May 31, 2025 (leaving Topaz maintained by an independent community group, v0.33.28 as of Nov 2026); **Warrant** ceased standalone releases and redirects to **WorkOS FGA**; and **Permify** changed its `LICENSE` file five times between 2022 and May 12, 2025 (`Apache-2.0 -> GPL-3.0 -> AGPL-3.0 -> Apache-2.0 -> AGPL-3.0`).
3. **Precomputed Permission Indexes Remain Largely Commercial**: While SpiceDB's open-source core provides Zanzibar `ZedTokens` and consistent-hash peer dispatch, its Leopard-style precomputed index (**AuthZed Materialize** and **Event Streams** pushing precomputed permissions into application databases) remains commercial/AuthZed Dedicated (early access). Teams needing both sub-10ms `LookupResources` and strict `ZedToken` freshness on OSS must either build a Tiger-style cache or accept higher tail latency.

## 2. Architecture & Consistency Semantics Comparison

| System                | Governance / License (Late 2026)                       | Datastores                                             | Snapshot / New-Enemy Token                                                                        | Distributed Dispatch                                            | Caveat / Conditional Missing Context                            |
| :-------------------- | :----------------------------------------------------- | :----------------------------------------------------- | :------------------------------------------------------------------------------------------------ | :-------------------------------------------------------------- | :-------------------------------------------------------------- |
| **SpiceDB** (AuthZed) | Single-vendor OSS (Apache-2.0); Materialize commercial | PostgreSQL, CockroachDB, Cloud Spanner, MySQL, `memdb` | **`ZedToken`** (`at_least_as_fresh`, `at_exact_snapshot`, `fully_consistent`, `minimize_latency`) | Consistent-hash ring peer dispatch (sub-checks cached per node) | Returns 3rd state (`CONDITIONAL`) listing missing caveat fields |
| **OpenFGA**           | **CNCF Incubating** (Apache-2.0)                       | PostgreSQL, MySQL, SQLite, `memory` (default!)         | None (no write token; choose 10s cache window vs. `HIGHER_CONSISTENCY` on every request)          | Stateless API servers over shared SQL + per-node caches         | Fails request with error when condition context is missing      |
| **Permify**           | Single-vendor (**AGPL-3.0** since May 2025)            | PostgreSQL, memory                                     | **`snap_token`** (`at_least_as_fresh`)                                                            | Stateless/clustered                                             | Supports attribute rules                                        |
| **Topaz**             | Community maintainers (post-Aserto SaaS shutdown)      | Edge SQLite / directory + OPA Rego                     | No Zanzibar zookie                                                                                | Embedded/sidecar                                                | Evaluated via OPA Rego                                          |

### Schema Expressiveness & Fail-Closed Caveats

- **Relation vs. Permission Split**: SpiceDB explicitly separates stored edges (`relation`) from computed rules (`permission`, never written). OpenFGA uses a single `define` keyword where writability is inferred from bracketed type restrictions.
- **Accidental vs. Intentional Fail-Closed**: On missing caveat context, SpiceDB returns a `CONDITIONAL` permissionship while OpenFGA returns an error. Naive application code (`if permissionship == HAS_PERMISSION` or `if err != nil { deny }`) fails closed in both cases, but production callers should handle `CONDITIONAL` explicitly to avoid silent authorization regressions.

## 3. Benchmarks, Failure Modes & Operational Gotchas

- **CockroachDB `fully_consistent` Gotcha in SpiceDB**: Verified in SpiceDB's datastore documentation and November 2026 audits—on **CockroachDB**, passing `fully_consistent` does **not** guarantee read-after-write consistency across all clock-skew windows. Applications requiring strict New Enemy protection on CockroachDB **must** persist the `ZedToken` returned by `WriteRelationships` and pass it via `at_least_as_fresh` (Zanzibar's canonical design).
- **OpenFGA Ephemeral Default**: OpenFGA's default `--datastore-engine` is `memory` (all tuples lost on restart); production manifests must fail closed if persistent PostgreSQL/SQLite config is omitted.
- **`LookupResources` Tail Latency**: Historical SpiceDB benchmarks on 100k–250k relationships with 3–5 levels of graph nesting show ~100 ms per `LookupResources` call without a precomputed Tiger/Materialize cache. For paginated list views over 10k+ objects, calling `LookupResources` synchronously on every page load saturates datastore IOPS; either pair with a Tiger-style bitmap cache keyed by `ZedToken` (re-checking only items whose stored `ZedToken` is newer than the cache revision) or push CDC events into local SQLite/Postgres read projections.
- **Agentic MCP Authorization**: SpiceDB's `zed` CLI now ships `zed mcp` (`zed mcp experimental-run` over HTTP) plus AuthZed's documented pattern for securing MCP tool calls with fine-grained ReBAC checks ([see starter draft](./spicedb-zed-mcp-agent-authz.md)).

## 4. Cross-Platform, Wasm & Edge Implications

- **Edge / Cloudflare Workers**: Zanzibar engines are stateful gRPC services backed by SQL/Spanner/CockroachDB and do not run natively inside Wasm isolates. For Cloudflare Workers (`id` / `Launchpad`), call SpiceDB/OpenFGA over HTTP/gRPC-Web from the edge with `minimize_latency` for non-sensitive reads, or maintain a per-tenant signed capability/projection cache in Durable Objects revalidated against `ZedToken` watermarks.
- **Android / Offline Clients**: Mobile clients cannot evaluate arbitrary Zanzibar graphs offline without replicating the entire authorization subgraph; pair server-side SpiceDB/OpenFGA with short-lived, cryptographically signed local capability tokens or offline-first Access Control CRDTs where disconnected operation is required.

## 5. Relevance to `developing-today/code` (`id`, Launchpad, Super, Fleet, Cloudflare/Nix)

- **Decision Threshold for `id` & `Fleet`**:
  - Choose **SpiceDB** when strict per-request **New Enemy** prevention (`ZedToken` + `at_least_as_fresh`) or multi-region Spanner/CockroachDB backing is required.
  - Choose **OpenFGA** when **CNCF Incubating governance**, Apache-2.0 neutrality, and lightweight SQLite/PostgreSQL self-hosting outweigh per-request snapshot tokens.
  - Avoid **Permify** unless AGPL-3.0 compliance is explicitly cleared.
- **MCP Tool Governance (`MCPx` / `Super`)**: SpiceDB's `zed mcp` pattern maps cleanly onto gating autonomous agent tool invocations in `Super` and `MCPx` with per-resource caveat checks.

## 6. Primary Citations & Links

- [Zanzibar Implementations Compared (Late 2026): SpiceDB, OpenFGA, Permify, Keto, Topaz, Warrant (Nov 2026)](https://dev.to/kanywst/zanzibar-implementations-compared-late-2026-spicedb-openfga-permify-keto-topaz-warrant-43nf)
- [AuthZed Docs — Installing Zed & `zed mcp` Reference](https://authzed.com/docs/spicedb/getting-started/installing-zed)
- [SpiceDB Issue #207 — Lookup Watch API & Tiger Cache Proposal](https://github.com/authzed/spicedb/issues/207)
