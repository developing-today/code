# Apache Casbin (Incubating) 2026: Go v3, `casbin-rs`, PERM Metamodel, AI Agent Zero-Trust Whitepaper, and vs. SpiceDB / OpenFGA / Cedar for `id` and `Fleet`

**Status:** Living Research Entry (Last verified: December 2026)
**Lane:** Research Library Lane 4 — Databases, AuthZ & Infra (`research-library-lane4`)
**Related Issues:** `#20785`
**Scope:** Apache Casbin (Incubating) architecture, PERM metamodel, Go `v3` migration, `casbin-rs` (`v2.20.0`) Rust/Tokio ecosystem, AWS VAMS 2.6 two-tier `FastEnforcer` deployment, Apache APISIX 3.17 gateway plugin, the December 2026 _Zero Trust Authorization for AI Agents_ whitepaper (RFC 8693 delegation & MCP tool/argument controls), IEEE 2026 graph/SMT formal verification research, and architectural trade-offs versus SpiceDB, OpenFGA, Cedar, and OPA for `id`, `Fleet`, `Super`, and `Launchpad`.

## 1. Executive Summary

**Apache Casbin (Incubating)** ([Apache Casbin Blog](https://casbin.apache.org/blog/)) is an Apache-2.0 licensed, embedded-first authorization library family built around the **PERM (Policy, Effect, Request, Matchers)** metamodel. Rather than mandating a single authorization paradigm or requiring a dedicated network service, Casbin lets applications express ACL, RBAC (with role hierarchies and multi-tenant domains), ABAC, RESTful path matching, priority rules, and custom graph/ReBAC models inside a single `.conf` model file evaluated in-process across Go (`20.6k` GitHub stars), Node.js (`2.9k`), Java (`2.7k`), Python (`1.8k`), Rust (`1.2k`), .NET (`1.3k`), PHP (`1.3k`), and C++.

During 2026, Casbin crossed three major inflection points:

1. **Apache Software Foundation Incubation:** Repositories migrated from the `casbin` GitHub organization into the `apache` organization under Apache Incubator governance (for example, `apache/casbin-Casbin.NET` `v2.21.0` on June 16, 2026 and `apache/casbin-pg-adapter`) ([Casbin.NET Releases](https://github.com/apache/casbin-Casbin.NET/releases)).
2. **Go `v3` & `casbin-rs` `v2.20.0` Stabilization:** Casbin Go `v3` (February 2026) introduced a clean semantic-versioned module path (`github.com/casbin/casbin/v3`) with full API and `.conf`/`.csv` policy compatibility plus optional LLM-assisted `Explain()` ([Upgrading Casbin (Go) from v2 to v3](https://casbin.apache.org/blog/upgrading-casbin-go-v2-to-v3/)), while Rust's `casbin-rs` reached `v2.20.0` (February 4, 2026; ~539k monthly downloads on Lib.rs, ~10K SLoC, Tokio `v1+`) ([Lib.rs `casbin`](https://lib.rs/crates/casbin)).
3. **Zero-Trust Authorization for AI Agents (December 2026):** Apache Casbin published a dedicated whitepaper formalizing five autonomous-agent authorization gaps (_intent_, _instruction_, _delegation_, _discovery_, and _speed_) and ten enforcement controls—including RFC 8693 `act` delegation-chain intersection and **human approval as a third authorization outcome** alongside allow and deny ([Apache Casbin AI Agent Whitepaper](https://casbin.apache.org/docs/ai-agent-authorization-whitepaper/)).

For `developing-today/code` (`id`, `Fleet`, `Super`, `Launchpad`), Casbin is **not** a replacement for Zanzibar-style relationship graph stores (`SpiceDB`/`OpenFGA`) on billion-edge object graphs, nor does it match `Cedar`'s SMT-backed formal analysis out of the box. Instead, Casbin excels as a **zero-hop, embedded PEP/PDP policy library** for Rust/Go/TypeScript edge services, API gateways, and per-tenant RBAC+ABAC tiers where sub-millisecond in-process evaluation and fail-closed simplicity outweigh distributed graph traversal.

## 2. Architecture: PERM Metamodel, Adapters, and Watchers

Casbin cleanly separates **authorization semantics** (`.conf` model), **policy storage** (adapters), **cross-node invalidation** (watchers), and **evaluation** (in-process `Enforcer` / `SyncedEnforcer` / `FastEnforcer`).

- **PERM Metamodel (`.conf`):** Every model defines four required sections—`[request_definition]` (`r`), `[policy_definition]` (`p`), `[policy_effect]` (`e`, e.g., allow-override or deny-override), and `[matchers]` (`m`)—plus optional `[role_definition]` (`g`, `g2`) for user-role, resource-role, and domain-scoped role inheritance hierarchies ([Lib.rs `casbin`](https://lib.rs/crates/casbin)).
- **Pluggable Storage Adapters (`persist.Adapter`):** Policies are plain string tuples (`p, alice, data1, read` or `g, alice, admin`) stored in files, PostgreSQL (`github.com/apache/casbin-pg-adapter`), MySQL, SQLite, Redis, MongoDB, or DynamoDB. Adapters support full reloads or scoped subsets via `LoadFilteredPolicy()` and incremental loading (`LoadIncrementalFilteredPolicy()`, shipped in Casbin.NET `v2.19.0` on November 1, 2025) ([Casbin.NET Releases](https://github.com/apache/casbin-Casbin.NET/releases)).
- **Watchers & Concurrency:** Because policy evaluation runs in-process against in-memory policy tables, multi-replica services rely on **Watchers** (Redis pub/sub, NATS, etcd, Kafka, etc.) to broadcast policy mutations across instances, paired with thread-safe `SyncedEnforcer` wrappers ([Open edX AuthZ ADR 0005](https://docs.openedx.org/projects/openedx-authz/en/release-verawood/decisions/0005-architecture-and-data-modeling.html)).
- **Explicit Non-Goals:** Casbin deliberately does **not** perform authentication (identity verification, password storage, or OIDC token issuance) and does not manage user directories; it strictly authorizes identities already established by an IdP (such as `Kanidm` or `Keycloak`) ([Lib.rs `casbin`](https://lib.rs/crates/casbin); [Kanidm + SpiceDB/OpenFGA Auth Boundary](./kanidm-112-oidc-plus-spicedb-openfga-and-spiffe-auth-boundary-for-fleet-and-homelab-2026.md)).

## 3. 2026 Ecosystem Evolution & Production Case Studies

### 3.1 Go `v2` → `v3` Migration & Adapter Type-Safety (Feb 2026)

In February 2026, Apache Casbin published its Go `v2` to `v3` upgrade guide ([Upgrading Casbin (Go) from v2 to v3](https://casbin.apache.org/blog/upgrading-casbin-go-v2-to-v3/)). The **only breaking change** is the Go module import path (`github.com/casbin/casbin/v2` → `github.com/casbin/casbin/v3`); all core APIs (`Enforce()`, `AddPolicy()`, `GetAllRoles()`) and `.conf`/`.csv` schemas remain identical. However, because Go treats `v2` and `v3` `model.Model` types as distinct packages, every `persist.Adapter` and middleware must target the same major version as the enforcer—mismatches fail cleanly at compile time rather than silently at runtime. Go `v3` also adds optional LLM-backed `enforcer.Explain(...)` via `SetAIConfig(...)` for human-readable policy explanations (which should remain strictly offline/auditing-only rather than in the hot request path).

### 3.2 `casbin-rs` (`v2.20.0`), `Node-Casbin` (`v5.51.1`), and Edge/Browser Deployment

- **Rust (`casbin-rs`):** Reached `v2.20.0` on February 4, 2026 (72 total releases, 37 stable, ~539,296 downloads/month, ~10K SLoC, Apache-2.0, Tokio `v1.0+`) ([Lib.rs `casbin`](https://lib.rs/crates/casbin)). Supports custom `{sub, obj, act}` tuples, `keyMatch` RESTful patterns, ABAC attribute expressions, RBAC with domains/resource roles, and priority/deny-override effects.
- **Node.js & Browser (`Node-Casbin`):** Shipped `v5.51.1` in June 2026 and runs in-process in both Node.js and browser/edge JS runtimes with zero separate PDP server ([FAUN.dev Node-Casbin vs. OPA 2026](https://faun.dev/toolbox/node-casbin-vs-open-policy-agent-opa/)).
- **Gateway Enforcement (`Apache APISIX 3.17.0`):** Validated in an August 2026 refresh using the built-in `authz-casbin` Lua Casbin plugin, allowing gateways to enforce ACL/RBAC/ABAC on the request path and update shared policies via plugin metadata without redeploying routes ([Apache Casbin Blog](https://casbin.apache.org/blog/)).

### 3.3 AWS Visual Asset Management System (VAMS 2.0 / 2.6, Nov 2026)

In November 2026, Apache Casbin documented how AWS's open-source **Visual Asset Management System (VAMS)**—used for managing physical AI visual assets—replaced Cognito groups with a two-tier `pycasbin` `FastEnforcer` architecture ([How AWS Uses Apache Casbin in VAMS](https://casbin.apache.org/blog/aws-visual-asset-management-system-casbin/)):

- **Tier 1 (Endpoint RBAC):** Checks whether the user's role may invoke the HTTP method and route path.
- **Tier 2 (Object-Level ABAC):** Evaluates `g(r.sub, p.sub) && eval(p.obj_rule) && r.act == p.act` against entity attributes (`databaseId`, `assetName`, `tags`). Both tiers must allow.
- **Fail-Closed Per-User Caching:** Policies are assembled dynamically per user from DynamoDB into an in-memory string adapter and cached for `60` seconds; if policy retrieval fails, VAMS falls back to a **deny-all policy** rather than failing open. VAMS `2.6` consolidates this behind a centralized API authorizer with Cognito OIDC federation.

### 3.4 Zero Trust Authorization for AI Agents Whitepaper (Dec 2026)

Published in December 2026 ([Whitepaper Web](https://casbin.apache.org/docs/ai-agent-authorization-whitepaper/); [PDF](https://casbin.apache.org/files/apache-casbin-zero-trust-authorization-for-ai-agents.pdf)), Apache Casbin's agent authorization framework directly addresses Model Context Protocol (MCP) and multi-agent systems:

- **Five Agent Authorization Gaps:** (1) _Intent gap_ (LLM picks wrong target/amount with confidence), (2) _Instruction gap_ (prompt injection blurs data and instructions), (3) _Delegation gap_ (multi-hop agent chains risk unioning permissions instead of intersecting them), (4) _Discovery gap_ (MCP servers add or mutate tools at runtime), and (5) _Speed gap_ (unattended loops outpace human reviews).
- **Four Core Principles:** _Verify every action, not every session_; _Assume the model is compromised_ (enforce in code outside the model, never rely on system prompts); _Grant least agency_ (OWASP); _Narrow, never widen_ (effective permission is the intersection of every identity in an **OAuth 2.0 Token Exchange RFC 8693 `act`** delegation chain).
- **Operational Controls:** Distinct IdP client identity per agent (`g` rules separate from human principals), argument-level tool checks (e.g., refund amount thresholds or email recipient domains), audience-isolated RAG/memory collections, **human approval as a third authorization outcome** (alongside allow and deny), JIT expiring grants, and automatic privilege reduction via single role-assignment mutations propagated by Watchers.

### 3.5 Formal Verification & Graph Optimization Research (IEEE 2026)

An IEEE 2026 journal paper (_"Casbin: A Graph-Based Approach for Efficient and Verifiable Cloud Authorization"_, vol. 23, pp. 11051–11068) proposes accelerating Casbin graph permission checks via sparse matrix-vector multiplication, applying **SMT solvers** for automated formal verification of Casbin policies, and using Graph RAG to assist policy authoring ([IEEE Computer Society CSDL](https://www.computer.org/csdl/journal/tq/2026/05/11594027/2hNw3Gdm3Xa)). These are academic research contributions rather than default upstream runtime features in `casbin-rs` or Go `v3`.

## 4. Comparison: Apache Casbin vs. SpiceDB, OpenFGA, Cedar, and OPA (2026)

| Dimension                           | Apache Casbin (Incubating)                                  | SpiceDB (AuthZed)                                                | OpenFGA (CNCF Incubating)                     | Cedar (CNCF Sandbox)                             | Open Policy Agent (OPA)                             |
| :---------------------------------- | :---------------------------------------------------------- | :--------------------------------------------------------------- | :-------------------------------------------- | :----------------------------------------------- | :-------------------------------------------------- |
| **Primary Model**                   | PERM metamodel (ACL, RBAC, ABAC, custom ReBAC)              | Zanzibar ReBAC graph (`Zed` schema)                              | Zanzibar ReBAC + conditions (`DSL`)           | Policy-as-code RBAC/ABAC + entity hierarchy      | General-purpose Rego (Datalog-derived)              |
| **Deployment**                      | Embedded library (in-process) or Casbin Server              | Dedicated gRPC/HTTP service + PG/CRDB/Spanner (or embedded mode) | Dedicated gRPC/HTTP service + PG/MySQL/SQLite | Embedded Rust/Wasm/Android library (`Cedarling`) | Sidecar/daemon or Wasm bundle                       |
| **Data Filtering / Reverse Lookup** | Weak natively (in-memory scan or custom SQL adapter)        | First-class (`LookupResources`, `LookupSubjects`)                | First-class (`ListObjects`, `ListUsers`)      | Partial evaluation / symbolic compilation        | Strong (`Compile` partial eval to SQL)              |
| **Formal Verification**             | Research-stage (IEEE 2026 SMT paper)                        | Runtime consistency (`ZedToken` / New Enemy)                     | Runtime weighted-graph checks                 | First-class built-in SMT (`SymCC` / `SymCert`)   | Unit tests (`opa test`), no built-in SMT            |
| **Best Fit**                        | Sub-ms in-process RBAC+ABAC, gateway plugins, edge/embedded | High-scale multi-hop ReBAC graphs with strict consistency        | Standardized ReBAC + AuthZEN + modular models | Provably sound ABAC/RBAC on Rust/Wasm/Android    | Kubernetes admission, infra & SQL-filtered policies |

_(Market note as of December 2026: Aserto's hosted Topaz control plane shut down on May 31, 2025; Permify was acquired by FusionAuth in November 2025; OPA's core maintainers moved from Styra to Apple in August 2025 while OPA remained under CNCF governance — [FAUN.dev Alternatives Dec 2026](https://faun.dev/toolbox/alternatives/node-casbin-alternatives/).)_

## 5. Failure Modes & Operational Trade-Offs

1. **Unbounded In-Memory Policy Growth:** Standard `LoadPolicy()` pulls the entire policy table into process RAM. Without `LoadFilteredPolicy()` / `LoadIncrementalFilteredPolicy()` or per-tenant scoped enforcers (like AWS VAMS's 60-second per-user DynamoDB cache), startup latency and memory spike linearly with tenant count.
2. **Watcher Propagation Lag & Revocation Windows:** Because enforcement is local to each replica, a revoked role or agent permission remains effective on peer nodes until the Watcher message arrives and reloads the policy—creating a stale-permission window analogous to Zanzibar's New Enemy problem unless paired with short-TTL tokens or synchronous checks on high-risk actions.
3. **`eval()` ABAC Injection & Performance Traps:** Models using `eval(p.obj_rule)` execute dynamic expressions on the hot path; untrusted user-controlled strings must never be interpolated into policy rules, and complex regex/`eval` matchers degrade throughput relative to pre-indexed role graphs.
4. **Weak Native Reverse-Index / Data Filtering:** Answering _"which 50 of 10 million documents can Alice read?"_ is Casbin's widest structural gap compared to `SpiceDB`, `OpenFGA`, or `OPA` partial evaluation ([FAUN.dev Node-Casbin vs. OPA 2026](https://faun.dev/toolbox/node-casbin-vs-open-policy-agent-opa/)). Attempting to model deep, fine-grained object-sharing graphs in Casbin leads to policy explosion.
5. **Cross-Language Parity Drift:** Although Casbin spans 8+ languages, feature cadence varies (e.g., Go `v3` `Explain()`, Casbin.NET `LoadIncrementalFilteredPolicy()`, `casbin-rs` Tokio async adapters), so polyglot stacks must pin and contract-test identical `.conf` models across every language binding.

## 6. Relevance to `developing-today/code` (`id`, `Fleet`, `Super`, `Launchpad`)

- **Clear Architectural Boundary (`Casbin` vs. `SpiceDB`/`OpenFGA`/`Cedar`):** For `Fleet` and `id` multi-tenant object graphs (document sharing, nested workspace permissions, reverse `LookupResources`), **SpiceDB** or **OpenFGA** remains the right primary ReBAC engine (see [SpiceDB 1.57–1.58 Hardening](./spicedb-1572-and-1580-dec-2026-ghsa-4342-cache-collision-signal-query-planner-batched-lookup-and-pg-crdb-hardening-for-fleet-and-id-2026.md) and [OpenFGA CNCF Incubating](./openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026.md)). Where **Apache Casbin (`casbin-rs` / `Node-Casbin`)** shines is as a lightweight, zero-network **Tier-1 endpoint/gateway RBAC+ABAC filter** inside Rust (`id`, `Super`) or Cloudflare Worker/edge services, mirroring AWS VAMS 2.6's fail-closed two-tier pattern.
- **Directly Actionable AI Agent Controls for `Launchpad` & `Fleet`:** Apache Casbin's December 2026 whitepaper provides an immediately reusable checklist for agentic tool execution: enforce **RFC 8693 `act` delegation-chain intersection** (narrow, never widen), assign distinct non-shared identities to every autonomous agent/schedule, isolate RAG/memory collections per principal audience, and treat **human approval as a first-class third PDP outcome** alongside allow/deny—integrating cleanly with [OpenID AuthZEN 1.0 + RFC 8693 PEP/PDP](./openid-authzen-10-final-jan-2026-coaz-mcp-obligations-and-rfc8693-spiffe-pep-pdp-architecture-with-envoy-gateway-spicedb-openfga-and-cerbos-on-talos-2026.md).
- **Wasm & Android Fit:** While `Node-Casbin` runs in browser/JS edge runtimes and `casbin-rs` compiles cleanly in Rust services, **Cedar (`Cedarling`)** currently provides stronger native Wasm/Android/SMT guarantees if formal policy verification on mobile/edge devices is required (see [Cedar Policy v4–v4.12](./cedar-policy-v4-to-v412-2025-2026-cncf-sandbox-cedarling-wasm-android-symcert-and-hybrid-rebac-vs-opa-spicedb-2026.md)).

## 7. Related Catalog Entries

- [SpiceDB 1.57.2 & 1.58.0 (Dec 2026): GHSA-4342 Cache-Collision Signal, Query Planner & PG/CRDB Hardening](./spicedb-1572-and-1580-dec-2026-ghsa-4342-cache-collision-signal-query-planner-batched-lookup-and-pg-crdb-hardening-for-fleet-and-id-2026.md)
- [OpenFGA (CNCF Incubating) 2025–2026: Zanzibar ReBAC, AuthZEN, Rust SDK Roadmap & SpiceDB Comparison](./openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026.md)
- [Cedar Policy v4–v4.12 (2025–2026): CNCF Sandbox, Cedarling Wasm/Android, SymCert & Hybrid ReBAC](./cedar-policy-v4-to-v412-2025-2026-cncf-sandbox-cedarling-wasm-android-symcert-and-hybrid-rebac-vs-opa-spicedb-2026.md)
- [OpenID AuthZEN 1.0 Final (Jan 2026): CoAZ, MCP Obligations & RFC 8693/SPIFFE PEP-PDP Architecture](./openid-authzen-10-final-jan-2026-coaz-mcp-obligations-and-rfc8693-spiffe-pep-pdp-architecture-with-envoy-gateway-spicedb-openfga-and-cerbos-on-talos-2026.md)
- [Kanidm 1.12 OIDC + SpiceDB/OpenFGA and SPIFFE Auth Boundary for Fleet and Homelab (2026)](./kanidm-112-oidc-plus-spicedb-openfga-and-spiffe-auth-boundary-for-fleet-and-homelab-2026.md)
- [Feldera DBSP (2025–2026): Rust IVM, Auth0 FGA 7B Permissions Index & Mini-FGA Scale-Out](./feldera-dbsp-2025-2026-rust-ivm-auth0-fga-7b-permissions-index-mini-fga-scale-out-and-s3-checkpoints-vs-spicedb-materialize-and-risingwave-2026.md)

## 8. Primary Sources

- [Apache Casbin (Incubating) Official Blog (`APISIX 3.17.0` refresh, Incubation notice, release posts)](https://casbin.apache.org/blog/)
- [Apache Casbin Whitepaper: Zero Trust Authorization for AI Agents (December 2026)](https://casbin.apache.org/docs/ai-agent-authorization-whitepaper/) ([PDF](https://casbin.apache.org/files/apache-casbin-zero-trust-authorization-for-ai-agents.pdf))
- [Upgrading Casbin (Go) from v2 to v3: A Complete Migration Guide (February 1, 2026)](https://casbin.apache.org/blog/upgrading-casbin-go-v2-to-v3/)
- [How AWS Uses Apache Casbin in Its Visual Asset Management System (November 1, 2026)](https://casbin.apache.org/blog/aws-visual-asset-management-system-casbin/)
- [Casbin (`casbin-rs` v2.20.0) — Lib.rs](https://lib.rs/crates/casbin)
- [Apache Casbin.NET Releases (`v2.16.0`–`v2.21.2`, ASF org migration)](https://github.com/apache/casbin-Casbin.NET/releases)
- [IEEE Computer Society (2026): _Casbin: A Graph-Based Approach for Efficient and Verifiable Cloud Authorization_ (vol. 23, pp. 11051–11068)](https://www.computer.org/csdl/journal/tq/2026/05/11594027/2hNw3Gdm3Xa)
- [FAUN.dev: Node-Casbin vs. Open Policy Agent (OPA) (2026)](https://faun.dev/toolbox/node-casbin-vs-open-policy-agent-opa/) & [Node-Casbin Alternatives (Dec 2026)](https://faun.dev/toolbox/alternatives/node-casbin-alternatives/)
- [Open edX AuthZ ADR 0005: `SyncedEnforcer` & `ExtendedAdapter` Architecture](https://docs.openedx.org/projects/openedx-authz/en/release-verawood/decisions/0005-architecture-and-data-modeling.html)
