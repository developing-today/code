# Zanzibar ReBAC Late-2026 Field Comparison: SpiceDB `v1.57.1`, OpenFGA `v1.22.1`, Permify `v1.7.6`, Ory Keto `v26.2.0`, SpiceDB Postgres FDW, and `CVE-2026-40091` for `Fleet` and `id` (2026)

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`lane4-b078`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: `Fleet`, `id`, `Super`, `Launchpad`, Talos/Kubernetes Homelab
- **Related catalog notes**:
  - [SpiceDB `v1.46`–`v1.56` (2025–2026): Composable Schemas, Unified Storage, Distributed Query Planner, Operator `v1.27`, and Materialize GA](./spicedb-v146-to-v156-2025-2026-composable-schemas-unified-storage-distributed-query-planner-operator-v127-and-materialize-ga-2026.md)
  - [SpiceDB `1.56.2` Security, Embedded Mode, Materialize GA, and Spanner/CRDB Fixes (2026)](./spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026.md)
  - [OpenFGA `1.15` to Late-2026: Querier AST CVEs, Modular Models, and AuthZEN](./openfga-115-to-late-2026-querier-ast-cves-modular-models-and-authzen-2026.md)
  - [OpenFGA v2 Weighted-Graph Check vs. SpiceDB Distributed Query Planner (2026)](./openfga-v2-weighted-graph-check-vs-spicedb-distributed-query-planner-2026.md)
  - [Kanidm `1.12` OIDC + SpiceDB / OpenFGA and SPIFFE Auth Boundary for `Fleet` and Homelab (2026)](./kanidm-112-oidc-plus-spicedb-openfga-and-spiffe-auth-boundary-for-fleet-and-homelab-2026.md)
  - [Cedar `v4.12` and Cedarling Wasm/Android Agent Guardrails for `id` and `Launchpad` (Starter)](./starter-cedar-v412-and-cedarling-wasm-android-agent-guardrails-for-id-and-launchpad-2026.md)

## Executive Summary

By November–December 2026, the self-hostable Google Zanzibar ReBAC ecosystem consolidated around **four actively shipping engines** ([Late-2026 Zanzibar Implementations Compared, Nov 14, 2026](https://dev.to/kanywst/zanzibar-implementations-compared-late-2026-spicedb-openfga-permify-keto-topaz-warrant-43nf); [Open Source Authorization 2026](https://startwithidentity.com/articles/top-7-open-source-authorization-tools/)):

| Engine       | Steward & Governance                                      | Verified Late-2026 Release   | Schema / Data Model Distinction                                                                                                                                                                                                                                          |
| ------------ | --------------------------------------------------------- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **SpiceDB**  | AuthZed (`Apache-2.0`)                                    | **`v1.57.1`** (Nov 10, 2026) | Strictly separates stored `relation` edges from computed `permission` rules (never written directly); ZedToken consistency; CEL caveats; Postgres, CockroachDB, Spanner, and MySQL datastores; **Postgres Foreign Data Wrapper (FDW)** with cursor support (`v1.52.0+`). |
| **OpenFGA**  | CNCF Incubating (Okta core maintainer; managed Auth0 FGA) | **`v1.22.1`** (Oct 28, 2026) | Unified `define` syntax where a relation is writable iff it declares a type restriction in brackets; high release cadence (31 releases in the 12 months through Sep 2026; [FAUN 2026 comparison](https://faun.dev/toolbox/openfga-vs-spicedb/)).                         |
| **Permify**  | **FusionAuth** (acquired Nov 20, 2025)                    | **`v1.7.6`** (Nov 5, 2026)   | Zanzibar-inspired ReBAC with attribute-aware rules and multi-tenant schema tooling; commercial stewardship shifted under FusionAuth in late 2025.                                                                                                                        |
| **Ory Keto** | Ory (`Apache-2.0`)                                        | **`v26.2.0`** (Mar 20, 2026) | Zanzibar namespaces integrating natively with Ory Kratos & Ory Hydra; slower release cadence than SpiceDB/OpenFGA in 2026.                                                                                                                                               |

## 1. Key Late-2026 Architectural Shifts in SpiceDB (`v1.52`–`v1.57.1`)

1. **Experimental Postgres Foreign Data Wrapper (FDW) with cursor support (`v1.52.0+`, Feb–Apr 2026)**: Lets PostgreSQL query SpiceDB permissions directly in SQL joins/filters with cursor pagination, addressing the classic "ORM / SQL list-filtering dual-database problem" without manually materializing every allowed ID set in application code ([AuthZed Changelog](https://authzed.com/changelog)).
2. **Composable Schemas, `self` keyword, and Cycle Detection (`v1.52.0+`)**: Reduces boilerplate in multi-team schemas, adds `zed validate` YAML validation files and `LookupResources` cycle detection, and surfaces affected permissions on schema diffs.
3. **AuthZed Materialize GA (Sep 2026) & AI/MCP Agent AuthZ**: Materialize pre-computes selected transitive relationships for consistent low-latency authorization on AuthZed Dedicated (with Terraform/OpenTofu support), while AuthZed added dedicated guidance for **securing an AI agent's MCP tool calls with fine-grained authorization** and OpenFGA/Oso migration assistants inside `spicedb-dev` ([AuthZed Changelog](https://authzed.com/changelog); [AuthZed Docs](https://authzed.com/docs/spicedb/concepts/zanzibar)).
4. **SpiceDB Operator & CockroachDB Watch hardening**: `spicedb-operator` added EndpointSlice peer watching (`#395`), `PodDisruptionBudget` support, explicit secret references (fixing multi-secret role collisions, `#417`), and CockroachDB rangefeed examples for the Watch API (`#413`; [`authzed/spicedb-operator` Releases](https://github.com/authzed/spicedb-operator/releases)).

## 2. Verified Security & Operational Failure Modes

- **`CVE-2026-40091` (SpiceDB `1.49.0`–`1.51.0` plaintext DSN leak)**: Starting SpiceDB with log level `info` logged the full `DatastoreConfig` DSN — including the **plaintext database password** — to stdout/log aggregators; fixed in **`v1.51.1`** (workaround: `warn`/`error` log level; [OX.Radar CVE-2026-40091](https://www.ox.security/ox-radar/cve/CVE-2026-40091/)).
- **Dual-write consistency vs. New Enemy Problem**: Writing domain objects to Postgres/Turso and tuples to SpiceDB/OpenFGA requires either a 2PC-like ordering (write tuples or outbox events transactionally, tolerating superfluous orphan tuples if the primary DB rolls back) or an async CDC/outbox processor, plus passing **ZedTokens** on reads to prevent New Enemy stale-ACL leaks ([AuthZed — Writing Relationships](https://authzed.com/blog/writing-relationships-to-spicedb)).
- **Schema lock-in**: Neither SpiceDB nor OpenFGA shares a portable schema interchange format; migrating between them requires translating the schema DSL and re-validating assertions.

## 3. Concrete Relevance to `Fleet`, `id`, `Super`, and Homelab

1. **Pin SpiceDB >= `v1.57.1` (never `1.49.0`–`1.51.0`) and gate `info` log scrubbing**: Enforce `v1.57.1+` in Nix/Kubernetes manifests for `Fleet` so `CVE-2026-40091`, MemDB/Postgres read-replica fixes (`v1.56.1`), and caveat security fixes (`v1.54.0`) are guaranteed present.
2. **Prototype SpiceDB Postgres FDW for `Super` / `Fleet` list endpoints**: Evaluate the Postgres FDW (`v1.52.0+` cursor support) against manual `LookupResources` pagination for authorized SQL list queries on CloudNativePG/Talos.
3. **Keep Cedar/Cedarling for local/Wasm/Android policy checks & SpiceDB for centralized multi-tenant ReBAC**: Use SpiceDB (`v1.57.1`) for server-side `Fleet`/`Super` graph permissions and MCP tool-call gating, while keeping embeddable Rust/Wasm engines (Cedar/Cedarling) for offline-capable `id` clients where a central ReBAC database is unreachable.

## References

1. [DEV Community — _Zanzibar Implementations Compared (Late 2026): SpiceDB `v1.57.1`, OpenFGA `v1.22.1`, Permify `v1.7.6`, Ory Keto `v26.2.0`_ (Nov 14, 2026)](https://dev.to/kanywst/zanzibar-implementations-compared-late-2026-spicedb-openfga-permify-keto-topaz-warrant-43nf)
2. [AuthZed Changelog — _Feb–Sep 2026 Releases (Materialize GA, Postgres FDW, Composable Schemas, Embedded Checks, `v1.52`–`v1.56`)_](https://authzed.com/changelog)
3. [OX.Radar — _`CVE-2026-40091`: SpiceDB `1.49.0`–`1.51.0` Plaintext Datastore DSN Leak_](https://www.ox.security/ox-radar/cve/CVE-2026-40091/)
4. [`authzed/spicedb-operator` Releases — EndpointSlices, PodDisruptionBudget, Explicit Secrets, CockroachDB Rangefeeds](https://github.com/authzed/spicedb-operator/releases)
5. [AuthZed Docs — _Google Zanzibar Concepts, ZedTokens & MCP Tool-Call AuthZ_](https://authzed.com/docs/spicedb/concepts/zanzibar)
6. [FAUN — _OpenFGA vs SpiceDB: Authorization Engines Comparison (2026)_](https://faun.dev/toolbox/openfga-vs-spicedb/)
7. [StartWithIdentity — _Open Source Authorization: OpenFGA vs SpiceDB vs OPA (Dec 1, 2026)_](https://startwithidentity.com/articles/top-7-open-source-authorization-tools/)
