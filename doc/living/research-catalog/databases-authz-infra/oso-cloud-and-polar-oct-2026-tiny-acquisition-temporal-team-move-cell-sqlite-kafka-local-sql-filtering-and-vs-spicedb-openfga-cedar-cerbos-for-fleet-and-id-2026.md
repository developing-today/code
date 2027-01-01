# Oso Cloud & Polar (2025–2026): October 2026 Tiny Acquisition, Team Move to Temporal, Cell-Based SQLite + Kafka Architecture, `list_local` SQL Pushdown, and Comparison vs. SpiceDB, OpenFGA, Cedar, and Cerbos for `Fleet` and `id` (2026)

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`lane4-b177`)
- **Last verified**: 2026-12-29
- **Tracking**: `Refs #20785`
- **Primary targets**: `Fleet`, `id`, `Super`, `Launchpad`, `Atlas`, Talos/Kubernetes Homelab
- **Related catalog notes**:
  - [Zanzibar ReBAC Late-2026 Field Comparison: SpiceDB `v1.57.1`, OpenFGA `v1.22.1`, Permify `v1.7.6`, Ory Keto `v26.2.0`, and Postgres FDW](./zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md)
  - [SpiceDB `1.57.2` and `1.58.0` (Dec 2026): `GHSA-4342` Cache Collision, Signal Query Planner, Batched Lookup, and PG/CRDB Hardening](./spicedb-1572-and-1580-dec-2026-ghsa-4342-cache-collision-signal-query-planner-batched-lookup-and-pg-crdb-hardening-for-fleet-and-id-2026.md)
  - [Cedar Policy `v4`–`v4.12` (2025–2026): CNCF Sandbox, Cedarling Wasm/Android, SymCert, and Hybrid ReBAC vs. OPA & SpiceDB](./cedar-policy-v4-to-v412-2025-2026-cncf-sandbox-cedarling-wasm-android-symcert-and-hybrid-rebac-vs-opa-spicedb-2026.md)
  - [Cerbos ePDP Wasm PBAC & Query Plan (2026)](./cerbos-epdp-wasm-pbac-query-plan-2026.md)
  - [Eclipse Biscuit Auth `v6` (2025–2026): Datalog Capability Tokens, Third-Party Blocks, Wasm/Android, and vs. SpiceDB/OpenFGA/Cedar](./eclipse-biscuit-auth-v6-2025-2026-datalog-capability-tokens-third-party-blocks-wasm-android-and-vs-spicedb-openfga-cedar-for-id-launchpad-and-fleet-2026.md)
  - [OpenID AuthZEN 1.0 Final (2026): PEP/PDP Wire API, Discovery, Batch Search, and Agentic IAM](./openid-authzen-10-final-2026-pep-pdp-wire-api-discovery-batch-search-openfga-cerbos-keycloak-268-spicedb-gaps-and-agentic-iam-for-fleet-and-id-2026.md)
  - [Temporal `v1.30` (2025–2026): MIT Durable Execution, Rust SDK GA, Worker Versioning GA, and Nexus GA](./temporal-v130-2025-2026-mit-durable-execution-rust-sdk-ga-worker-versioning-ga-nexus-ga-and-cloud-run-serverless-workers-vs-restate-and-cloudflare-workflows-for-fleet-and-launchpad-2026.md)

## Executive Summary

**Oso** pioneered declarative logic-based application authorization via **Polar** (a Prolog-style policy language with `actor`/`resource` blocks and partial evaluation for SQL list filtering), initially shipping an open-source Rust/Wasm/C-API library (`osohq/oso`) before pivoting to the closed-source **Oso Cloud** SaaS. In **October 2026**, Oso underwent a landmark split that reshapes vendor-risk calculus across the managed authorization market:

- **Tiny Ltd (`TSX: TINY`) acquired Oso Cloud's assets** in a transaction that closed **October 1, 2026** and was announced **October 6, 2026**, committing to keep Oso Cloud operating with a smaller dedicated team ([Oso Acquisition Announcement, Oct 6, 2026](https://www.osohq.com/post/oso-has-been-acquired-by-tiny); [Permit.io Analysis, Oct 13, 2026](https://www.permit.io/blog/migrate-from-oso-to-permit)).
- **Most of the Oso engineering and leadership team (including co-founder & CEO Graham Neray) joined Temporal** on **October 6, 2026** to embed AI agent authorization directly into Temporal's Durable Execution substrate ([Temporal Blog, Oct 6, 2026](https://temporal.io/blog/oso-security-joins-temporal-accelerate-ai-agent-security); [Business Wire, Oct 6, 2026](https://www.businesswire.com/news/home/20261006521085/en/Oso-Team-Joins-Temporal-to-Build-Agent-Authorization-into-Execution)).
- **Legacy open-source `osohq/oso` was archived read-only on October 22, 2026** (having been deprecated in **December 2023**), leaving no maintained self-hostable Polar runtime ([`osohq/oso` GitHub](https://github.com/osohq/oso/issues)).

This follows **WorkOS FGA's November 15, 2025 sunset** ([Oso Migration Post, Sep 3, 2025](https://www.osohq.com/post/migrating-workos-fga-to-oso)), underscoring a decisive lesson for `Fleet`, `id`, `Super`, and `Launchpad`: **adopt Oso's strongest architectural ideas**—SQL partial-evaluation pushdown (`list_local`) and durable-execution approval persistence—**without taking a dependency on a proprietary, SaaS-only policy language**.

## 1. History & Evolution (2021–2026)

1. **OSS Polar Era (2021–2023)**: Oso shipped an embeddable Rust core (`polar-core`, `polar-c-api`, `polar-wasm-api`) with bindings for Python, Node.js, Go, Java, Ruby, and Rust, introducing `actor`/`resource` blocks and ORM/SQL data filtering in Oso `0.20` ([Oso `0.20` Release](https://www.osohq.com/post/release-oso-0-20)). In **December 2023**, Oso deprecated the standalone open-source library to focus on **Oso Cloud**, leaving downstream issues (`RUSTSEC-2024-0375` on `atty`, Python `cffi~=1.15` pin conflicts, and `polar_wasm_api_bg.wasm` Lambda bundling bugs) unresolved until the repository was formally archived read-only on **October 22, 2026** ([`osohq/oso` Issues](https://github.com/osohq/oso/issues)).
2. **Managed SaaS & AI Agent Pivot (2025–H1 2026)**: Oso Cloud positioned itself as high-availability Authorization-as-a-Service (targeting `99.99%` uptime and `<10 ms` check latency), absorbed WorkOS FGA migrations prior to WorkOS FGA's **November 15, 2025** shutdown, and pivoted heavily into AI agent access control in early 2026—publishing _Oso for Coding Agents_ (Mar 13, 2026), Tailscale Aperture integration (Feb 19, 2026), and joint Oso/Cyera research (Mar 19, 2026) reporting that **96% of 3.6 billion permissions across 2.4 million workers go unused**, creating severe blast radius when AI agents inherit human credentials ([Oso Blog Updates](https://www.osohq.com/x-test-x/blog-updates)).
3. **October 2026 Asset/Team Split**: On **October 1, 2026** (announced **October 6, 2026**), Tiny Ltd acquired the Oso Cloud product assets while the core Oso team joined **Temporal** to build durable, retry-safe AI agent authorization inside Temporal's workflow execution engine ([Oso Blog](https://www.osohq.com/post/oso-has-been-acquired-by-tiny); [Temporal Blog](https://temporal.io/blog/oso-security-joins-temporal-accelerate-ai-agent-security)).

## 2. Architecture: Cell-Based SQLite + Global Kafka & Hybrid SQL Partial Evaluation

### Read/Write Path & Consistency Model (Verified from Oso Engineering Disclosures)

Unlike Zanzibar/Spanner engines that run distributed consensus per shard or serve reads with causal `zookie`/`ZedToken` timestamps, Oso Cloud's published reliability architecture uses a **cell-based SQLite read plane fed by a global Kafka write log** ([Inside Oso Cloud's Reliability Architecture, Oct 21, 2025](https://www.osohq.com/post/oso-reliability-resilience)):

- **Read Plane**: Each Oso Cloud service instance is deployed alongside a local **SQLite** database holding replicated authorization facts, allowing horizontal scale-out for read bursts in minutes, sub-`10 ms` p95/typical check latency (vendor claim), and optional customer-hosted **Fallback Nodes** so authorization reads continue if Oso Cloud is unreachable ([Webflow Case Study](https://www.osohq.com/customers/webflow)).
- **Write Plane**: Every fact write is published to a **global Kafka cluster** to establish total write ordering, then asynchronously consumed by all regional cells and applied to their local SQLite databases.
- **Explicit Trade-Offs & Failure Modes**:
  - **Bounded eventual consistency / replica lag**: Under write bursts exceeding local SQLite persistence throughput, cells serve stale reads. Oso publicly documented maximum observed replica lag ranging from **`500 ms` in `us-east-1`** to **`960 ms` in `ap-southeast-3`** ([Oso Reliability Architecture](https://www.osohq.com/post/oso-reliability-resilience)). Without a Zanzibar-style causal freshness token tied to domain mutations, rapid revoke-then-check sequences remain exposed to the classic **New Enemy Problem** during lag spikes.
  - **Global Kafka write latency**: Every write incurs a round-trip to the global Kafka cluster, with worst-case write latencies up to **`1 s`** depending on regional proximity to the Kafka cluster.
  - **Operational telemetry (vendor-reported)**: Mean time to acknowledge pages of `53 s` (Jan–Jun 2025) and `<2 min` version rollbacks.

### Polar & Hybrid Local Authorization (`list_local` / `authorize_local`)

Oso Cloud's most enduring technical contribution is its two-tier approach to **list filtering**—solving the "which rows in my application database can this user see?" problem ([List Filtering Docs](https://www.osohq.com/docs/develop/enforce/list-filtering); [Local Authorization SDK Reference](https://www.osohq.com/docs/reference/sdks/local-authorization)):

| Mode                                   | API                                                                           | How It Works                                                                                                                                                                                  | Documented Optimal Scale                        | Primary Trade-Off                                                                                                                                                      |
| -------------------------------------- | ----------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Centralized List Filtering**         | `list` / `listPaginated`                                                      | Evaluates all facts in Oso Cloud and returns authorized resource IDs to pass into an app DB `IN (...)` query.                                                                                 | Up to **~10,000** authorized resources per user | App-memory ID buffering; poor fit for SQL `JOIN`, `ORDER BY`, and `OFFSET`/keyset pagination over large tables.                                                        |
| **Local List Filtering / Local AuthZ** | `list_local`, `authorize_local`, `evaluateLocalFilter`, `evaluateLocalSelect` | Oso Cloud evaluates centralized facts (e.g., org roles) and compiles residual Polar rules into **SQL `WHERE` fragments** via configured Data Bindings, executed directly by the app database. | **Millions** of resources per user              | Requires maintaining SQL schema-to-Polar data bindings and auditing generated SQL query plans/indexes; unbound variables without domain constraints fail list queries. |

## 3. Pricing, Licensing & Commercial Boundaries

- **OSS Polar (`osohq/oso`)**: Apache-2.0, **archived read-only October 22, 2026**—unsuitable for new production systems due to unpatched transitive Rust/Python dependencies (`RUSTSEC-2024-0375`).
- **Oso Cloud (SaaS)**: Closed-source, no self-hosted open-source server. Live `osohq.com` pricing for Oso Cloud authorization is sales-gated/unpublished ([StartWithIdentity Audit, Oct 30, 2026](https://startwithidentity.com/vendors/authorization/oso/)). On **AWS Marketplace**, Oso Cloud lists a **Growth** annual contract at **`$300,000 / 12 months`** covering up to **`10,000` MAUs** (human users invoking unlimited agents) with usage-based overages, plus a Custom per-unit contract ([Oso Cloud AWS Marketplace](https://aws.amazon.com/marketplace/pp/prodview-yfrcckxjwsdhw)). Separately, _Oso for Agents_ published `$0` (up to 3 users) and `$15/user/month` (up to 25 users).
- **Post-Acquisition Uncertainty (Speculation vs. Verified Fact)**:
  - _Verified_: Tiny Ltd owns Oso Cloud assets; no shutdown or cutover date has been announced; most original engineers moved to Temporal.
  - _Risk / Inference_: With core R&D talent shifted to Temporal, long-term Polar language evolution, SDK cadence, and OpenID AuthZEN 1.0 conformance under Tiny are unverified and should be treated as high vendor lock-in risk.

## 4. Comparison vs. Self-Hostable & Standards-Based AuthZ Stack (Late 2026)

| Engine                     | Model & Language                   | Self-Hostable / OSS License                    | SQL / List Pushdown                                     | Wasm / Android / Edge Support                   | Consistency / Architecture                              |
| -------------------------- | ---------------------------------- | ---------------------------------------------- | ------------------------------------------------------- | ----------------------------------------------- | ------------------------------------------------------- |
| **Oso Cloud**              | Hybrid RBAC/ReBAC/ABAC (**Polar**) | **No** (OSS archived Oct 2026; Tiny SaaS only) | **Strong** (`list_local` SQL `WHERE` compiler)          | SaaS HTTP SDKs only (legacy Wasm archived)      | Cell-local SQLite + global Kafka (`500–960 ms` max lag) |
| **SpiceDB (`v1.58`)**      | Zanzibar ReBAC + CEL caveats       | **Yes** (`Apache-2.0`, AuthZed)                | **Postgres FDW** (`v1.52+` cursors) + `LookupResources` | Server-side Go/gRPC; embedded check mode        | `ZedToken` causal consistency on PG / CRDB / Spanner    |
| **OpenFGA (`v1.22`)**      | Zanzibar ReBAC + AuthZEN           | **Yes** (`Apache-2.0`, CNCF Incubating)        | `ListObjects` / weighted-graph check                    | Server-side Go; Rust SDK roadmap                | PG / MySQL / SQLite                                     |
| **Cedar (`v4.12`)**        | ABAC + entity-hierarchy ReBAC      | **Yes** (`Apache-2.0`, CNCF Sandbox, Rust)     | Partial evaluation + SymCert verification               | **First-class Rust, Wasm, Android (Cedarling)** | Stateless / embedded in-process                         |
| **Cerbos (`ePDP`)**        | PBAC / ABAC (YAML + CEL)           | **Yes** (`Apache-2.0`, Go + Wasm ePDP)         | **Query Plan API** (SQL/ORM filter AST)                 | **Wasm ePDP** (Cloudflare Workers / edge)       | Stateless PDP / GitOps policy bundles                   |
| **Eclipse Biscuit (`v6`)** | Datalog capability tokens          | **Yes** (`Apache-2.0`, Rust)                   | Local Datalog facts                                     | **First-class Rust, Wasm, Android**             | Offline-verifiable attenuated crypto tokens             |

## 5. Cross-Platform, Wasm, Android & AI Agent Implications

1. **No viable Wasm/Android runtime for Polar**: Because `osohq/oso` (including `polar-wasm-api`) is archived and Oso Cloud is a network-dependent SaaS, Polar cannot run offline inside `id` Android clients, Roc/Rust edge binaries, or Cloudflare Workers. **Cedar (`v4.12`/Cedarling)**, **Eclipse Biscuit (`v6`)**, and **Cerbos ePDP** fill that exact embedded Wasm/Android niche with active Apache-2.0 Rust/Wasm toolchains.
2. **Durable Execution + Agent AuthZ (Temporal's Thesis)**: The Oso team's move to Temporal highlights a real systems requirement beyond static RBAC/ReBAC: when an AI agent requests human approval (e.g., refund, destructive repo action, cluster mutation) and the worker crashes or retries, **the approval or rejection must be durably persisted in the execution log** so a retry cannot bypass a denial or re-prompt a user ([Temporal Blog, Oct 6, 2026](https://temporal.io/blog/oso-security-joins-temporal-accelerate-ai-agent-security)). For `Fleet` and `Launchpad`, this applies equally whether durable workflows run on **Temporal**, **Restate**, or **Cloudflare Workflows**.

## 6. Concrete Relevance & Recommendations for `Fleet`, `id`, `Super`, and `Launchpad`

1. **Do not adopt Oso Cloud or legacy `osohq/oso` Polar**: Between the December 2023 OSS deprecation, the October 22, 2026 archive, the `$300k/yr` AWS Marketplace Growth tier, and the October 2026 Tiny/Temporal split, Polar carries unacceptable governance and supply-chain risk compared to CNCF/Apache-2.0 alternatives.
2. **Steal the `list_local` pattern using open primitives**: For `Super` and `Fleet` list endpoints over PostgreSQL/CloudNativePG or Turso, avoid unbounded `LookupResources` ID arrays (`>10k` rows) by pairing **SpiceDB Postgres FDW** (for graph/ReBAC joins) or **Cerbos Query Plan / Cedar partial evaluation** (for ABAC/SQL `WHERE` pushdown).
3. **Separate AuthZ PEP/PDP via OpenID AuthZEN 1.0**: Keep `Fleet` and `Launchpad` enforcement points decoupled from any single vendor's SDK so switching between SpiceDB, OpenFGA, Cerbos, or Cedar never requires rewriting call sites.
4. **Harden agentic workflows against overpermissioning & retry bypass**: Apply Oso/Cyera's 96%-unused-permission warning to `id`/`Fleet` agents by issuing **short-lived, attenuated capability tokens** (Eclipse Biscuit / SPIFFE + RFC 8693 token exchange) rather than inheriting human roles, and persisting human approval/denial decisions inside durable workflow state (`Temporal` / `Restate` / `Cloudflare Workflows`).

## References

1. [Oso Blog — _Oso Cloud has been Acquired by Tiny_ (Graham Neray, Oct 6, 2026)](https://www.osohq.com/post/oso-has-been-acquired-by-tiny)
2. [Temporal Blog — _Accelerating AI agent security — Welcome Oso team_ (Oct 6, 2026)](https://temporal.io/blog/oso-security-joins-temporal-accelerate-ai-agent-security)
3. [Business Wire — _Oso Team Joins Temporal to Build Agent Authorization into Execution_ (Oct 6, 2026)](https://www.businesswire.com/news/home/20261006521085/en/Oso-Team-Joins-Temporal-to-Build-Agent-Authorization-into-Execution)
4. [Oso Blog — _Inside Oso Cloud's Reliability Architecture_ (Oct 21, 2025)](https://www.osohq.com/post/oso-reliability-resilience)
5. [Oso Cloud Docs — _List Filtering (Centralized vs. Local SQL Pushdown)_](https://www.osohq.com/docs/develop/enforce/list-filtering)
6. [Oso Cloud Docs — _Local Authorization SDK Reference (`list_local`, `authorize_local`, `evaluateLocalFilter`)_](https://www.osohq.com/docs/reference/sdks/local-authorization)
7. [GitHub — `osohq/oso` Archived Repository & Issues (Archived Oct 22, 2026)](https://github.com/osohq/oso/issues)
8. [Oso Blog — _Migrating WorkOS FGA to Oso_ (WorkOS FGA Sunset Nov 15, 2025)](https://www.osohq.com/post/migrating-workos-fga-to-oso)
9. [AWS Marketplace — _Oso Cloud_ (`$300,000`/yr Growth Contract, 10k MAUs)](https://aws.amazon.com/marketplace/pp/prodview-yfrcckxjwsdhw)
10. [StartWithIdentity — _Oso: The Pivot to AI Agent Security & Pricing Transparency Audit_ (Checked Oct 30, 2026)](https://startwithidentity.com/vendors/authorization/oso/)
11. [Permit.io — _What Happened to Oso? Tiny, Temporal, and Migration Analysis_ (Oct 13, 2026)](https://www.permit.io/blog/migrate-from-oso-to-permit)
12. [Oso Customer Story — _Webflow (Fallback Nodes & Sub-10ms Checks)_](https://www.osohq.com/customers/webflow)
