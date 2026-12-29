# Cerbos (v0.49–v0.58.0, 2025–2026): Stateless PBAC/ABAC, WebAssembly ePDP v2, Strict Evaluation, and Database Query Planning

- **Status**: `r2` (Deep Research)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [Policy Pushdown & Query Planning for SQL and Graph Databases (Starter)](./policy-pushdown-query-planning-sql-graph-starter.md)
  - [OpenFGA CNCF Incubating & SpiceDB AuthZEN Comparison](./openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026.md)
  - [Cedar 4.x vs OpenFGA & OPA Formal Verification](../infra-and-databases/cedar-413-vs-openfga-121-and-opa-formal-verification-rebac-abac-2026.md)

## 1. Executive Summary & Scope

Cerbos is an open-source (Apache 2.0) stateless Policy-Based / Attribute-Based Access Control (PBAC/ABAC) authorization engine written in Go, using human-readable YAML/JSON policies backed by Google Common Expression Language (CEL) conditions. Between December 2025 (`v0.49.0`) and November 2026 (`v0.58.0`), Cerbos matured three major architectural capabilities: (1) a redesigned **WebAssembly Embedded PDP (ePDP v2)** enabling sub-millisecond in-process authorization in browsers, Node.js, and edge runtimes with per-tenant dynamic scope filtering; (2) **strict evaluation mode** (`v0.55.0`) and hardened **Query Plan** residual evaluation (`v0.56.0`–`v0.58.0`) with reference ORM/vector-DB adapters; and (3) **OpenID AuthZEN** interoperability plus **Cerbos Synapse** for context enrichment.

## 2. Architecture & Design Mechanics

- **Stateless PDP + RuleTable Engine**: Unlike Zanzibar/ReBAC stores (SpiceDB, OpenFGA) that maintain a central relationship graph database, Cerbos PDP is stateless: callers pass principal attributes, resource attributes, and actions per check. Internally, Cerbos compiles YAML policies and CEL conditions (`CEL 0.30.0` with constant folding as of `v0.55.0`) into an indexed `RuleTable` using Roaring/sparse bitmaps (`v0.52.0` `#3041`, `v0.54.0` `#3200`) and interned bindings (`v0.54.0` `#3228`) for low-allocation evaluation.
- **Policy Hierarchy & Scoped Multi-Tenancy**: Supports Resource Policies, Principal Policies, Derived Roles (dynamic role synthesis from attributes), and hierarchical dotted Scopes (e.g., `acme.eu.prod`) with `lenientScopeSearch` and `scopePermissions` (`v0.56.0` `#3389` rejects conflicting `scopePermissions`; `v0.58.0` `#3479` matches scopes per policy rather than per policy type).
- **WebAssembly Embedded PDP (ePDP v2)**: Introduced in Cerbos Hub on January 26, 2026 (paired with PDP `v0.49.0`–`v0.54.0` engine changes omitting server-only index/ruletable marshalling from ePDP builds `#3114`/`#3278`). Cerbos Hub compiles Git-backed policy stores into stripped Wasm bundles distributed via CDN, consumed via `@cerbos/embedded-client` (replacing `@cerbos/embedded`). Per-deployment **ePDP rules** filter which resources, actions, scopes, roles, and versions ship in a client bundle—preventing leakage of server-side admin policies into browser/edge clients—and support dynamic tenant scope filtering at fetch time.
- **Query Planner (Partial Evaluation)**: When listing/filtering thousands of database rows, calling `CheckResources` per row is prohibitive. Cerbos's `PlanResources` API performs partial evaluation over CEL conditions, returning a simplified AST filter (`ALWAYS_ALLOWED`, `ALWAYS_DENIED`, or `CONDITIONAL` expression tree) that adapters translate into native SQL `WHERE` clauses or vector/document filters (Prisma, Drizzle, Mongoose, Convex, SQLAlchemy, LangChain/ChromaDB).
- **Cerbos Synapse**: A commercial/licensed context enrichment layer (distribution licence keys added in Hub Jun 2026) that bridges external data/ReBAC context into stateless PDP decisions.

## 3. History & 2025–2026 Evolution

- **`v0.49.0`–`v0.51.0` (Dec 2025–Feb 2026)**: Added ePDP v2 policy source (`#2840`), `InspectPolicies` API (`#2836`), AuthZEN output serialization fixes (`#2837`), `xxhash` row deduplication (`#2903`), AST caching in rule tables (`#2878`), and role policy versioning (`#2917`).
- **Jan–Feb 2026 (Hub)**: Shipped redesigned **ePDP v2** architecture (`@cerbos/embedded-client`), bundler-specific Wasm snippets (Vite, Webpack, Rspack, Next.js Turbopack, Node.js), and **Tailscale Aperture** integration.
- **`v0.52.0`–`v0.54.0` (Apr–Jul 2026)**: Embedded mode awareness (`#2964`), Roaring bitmaps (`#3041`), AuthZEN batch optional context (`#3115`), `cerbos compile-store` (`#3251`), auto-configured `GOMEMLIMIT` from cgroups (`#3259`), removal of legacy bundle v1 (`#3275`), and SeaweedFS replacing MinIO in test/storage stacks (`#2976`).
- **`v0.55.0` (Aug 13, 2026)**: **Strict evaluation mode (`#3312`)**—CEL evaluation errors in conditions/variables now deny the affected action instead of silently skipping the rule. Upgraded to `CEL 0.30.0` with constant folding (`#3296`, `#3316`) and multiple JWT support (`#3283`).
- **`v0.56.0`–`v0.58.0` (Sep–Nov 2026)**:
  - `v0.56.0` (Sep 29, 2026): Fixed principal policy precedence in the query planner (`#3391`); added `audit.hub.workspaceID`; Go 1.27.
  - `v0.57.0` (Oct 23, 2026): Fixed over-permissive query plans when resource policies contained only `DENY` rules for a role (`#3436`) and fixed `has()` emission in query plans (`#3435`); pre-filtered globs in `RuleTable` (`#3405`); published agent skills and `llms.txt` (`#3421`).
  - `v0.58.0` (Nov 23, 2026): Added automated differential testing of `Plan` against `Check` by evaluating plan residuals on concrete resources (`#3471`), per-policy scope matching (`#3479`), and principal policy version resolution (`#3485`).
  - Hub (Aug–Nov 2026): Added `age`-encrypted audit log exports, deployment freeze/rollback, and multi-approver deployment sign-off checks.

## 4. Design Trade-Offs & Failure Modes

| Dimension                                | Strength                                                                     | Trade-Off / Failure Mode                                                                                                                                                                                                           |
| :--------------------------------------- | :--------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Stateless ABAC/PBAC**                  | Zero central DB bottleneck; trivial horizontal scaling & Wasm edge embedding | Cannot traverse transitive multi-hop graphs (e.g., nested folder/team inheritance) without pairing with a ReBAC store (SpiceDB/OpenFGA) or Synapse                                                                                 |
| **Partial Evaluation (`PlanResources`)** | Avoids N+1 authorization RPCs on list queries                                | Historically a subtle bug surface: `v0.53.0` (`#3137`), `v0.56.0` (`#3391`), and `v0.57.0` (`#3436`) all fixed planner/override/DENY-only soundness bugs; `v0.58.0` (`#3471`) adds differential residual testing to close this gap |
| **CEL Error Semantics**                  | Flexible, familiar expression language                                       | Default (non-strict) mode treats CEL errors as unsatisfied conditions—potentially skipping a `DENY` rule; production deployments should enable `strictEvaluation` (`v0.55.0+`)                                                     |
| **Wasm ePDP Compilation**                | Sub-millisecond local checks in browser/edge with zero network hops          | Compiling and hosting ePDP Wasm bundles is coupled to **Cerbos Hub** (commercial SaaS/on-prem control plane), whereas the core Go PDP server is self-hostable Apache 2.0                                                           |
| **Audit & Compliance**                   | Structured decision traces & `age`-encrypted Hub exports                     | In-browser ePDPs must never hold secret business rules or enforce sole security boundaries without server-side verification                                                                                                        |

## 5. Benchmarks, Standards & Verification Separation

- **Verified Facts (Primary Sources)**:
  - Cerbos PDP reached `v0.58.0` on Nov 23, 2026 (with `0.59.0-prerelease` tracked in docs), compiled on Go 1.27 with `CEL 0.30.0`, Roaring bitmaps, and `strictEvaluation` ([GitHub Releases](https://github.com/cerbos/cerbos/releases)).
  - Cerbos Hub shipped ePDP v2 (`@cerbos/embedded-client`) on Jan 26, 2026, `age`-encrypted audit exports on Aug 11, 2026, and deployment sign-off checks on Nov 12, 2026 ([Cerbos Hub Release Notes](https://docs.cerbos.dev/cerbos-hub/release-notes.html)).
  - Official Query Plan adapters cover Prisma, Drizzle, Mongoose, Convex, LangChain/ChromaDB, and SQLAlchemy ([Cerbos Query Plan Adapters](https://docs.cerbos.dev/cerbos/latest/recipes/query-plan-adapters/index.html)).
  - Implements OpenID **AuthZEN** batch/response APIs (`v0.49.0` `#2837`, `v0.52.0` `#3115`).
- **Vendor Claims (Requires Independent Validation)**:
  - Sub-millisecond / nanosecond-scale in-process ePDP policy evaluation (with JSON marshalling dominating overhead) is claimed qualitatively by Cerbos ([Cerbos ePDP article](https://www.cerbos.dev/news/rise-of-embeddable-pdps-in-architectures)) without a standardized public cross-runtime benchmark suite.
- **Speculation / Open Questions**:
  - Whether Cerbos will open-source a standalone local CLI compiler for Wasm ePDP bundles independent of Cerbos Hub remains unclear.

## 6. Cross-Platform, Wasm & Android Implications

- **Cloudflare Workers & Browser (Wasm)**: ePDP v2's Wasm bundle model with `@cerbos/embedded-client` is directly usable in Cloudflare Workers and browser UIs (e.g., hiding/showing controls instantaneously without RPC latency), provided server-side APIs still enforce authoritative checks.
- **Android / Rust / Native**: Cerbos offers official Rust, Go, Java, Python, .NET, PHP, and JS SDKs for calling a PDP sidecar/service over gRPC/HTTP. On Android or offline-first Rust clients (`id`), Wasm ePDP bundles can be hosted via `wasmtime`/`wazero` or JS bridges, though self-hosted workflows without Cerbos Hub would either run a local Go PDP or prefer **Cedar** (native Rust crate) for pure embedded offline ABAC.

## 7. Relevance to `developing-today/code` (`id`, `Super`, `Fleet`, `Launchpad`, Cloudflare/Nix)

- **Layered AuthZ (`ReBAC` + `ABAC`)**: For `Super` and `Fleet`, pair a ReBAC graph store (SpiceDB or OpenFGA) for relationship/ownership traversal with Cerbos (or Cedar) for stateless attribute/time/quota conditions and SQL query-plan pushdown via Drizzle/Prisma/PostgreSQL.
- **Cloudflare Edge & Tailscale Homelab**: Cerbos's Wasm ePDP + Tailscale Aperture integration fits Cloudflare Workers edge gating and Tailscale-connected homelab services cleanly, though the Hub dependency for ePDP builds should be weighed against native Rust **Cedar** (`cedar-policy`) for zero-SaaS self-hosted Nix deployments.
- **Soundness Testing Pattern**: Adopting Cerbos `v0.58.0`'s differential testing pattern—evaluating query-plan residuals against concrete `Check` verdicts (`#3471`)—is immediately valuable for any custom policy/filter engine in `id` or `Super`.

## 8. Primary Citations

1. [Cerbos PDP GitHub Releases (`v0.49.0`–`v0.58.0`)](https://github.com/cerbos/cerbos/releases)
2. [Cerbos Hub Release Notes (2025–2026)](https://docs.cerbos.dev/cerbos-hub/release-notes.html)
3. [Cerbos Query Plan Adapters Documentation](https://docs.cerbos.dev/cerbos/latest/recipes/query-plan-adapters/index.html)
4. [The Rise of Embeddable PDPs in Modern Architectures (Cerbos, Apr 2025)](https://www.cerbos.dev/news/rise-of-embeddable-pdps-in-architectures)
