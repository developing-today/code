# OpenFGA Experimental `weighted_graph_check` (v2 Check) & Late-2026 CVEs vs. SpiceDB `v1.56` (2026)

- **Slug**: `openfga-v2-weighted-graph-check-vs-spicedb-distributed-query-planner-2026`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b063`
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Starter: OpenFGA `weighted_graph_check`, `CVE-2026-55689` & SpiceDB Eval for `id`](./openfga-weighted-graph-cve-2026-55689-and-spicedb-eval-for-id-starter.md)
  - [OpenFGA 1.15 to Late 2026: Querier AST, CVEs, Modular Models & AuthZEN](./openfga-115-to-late-2026-querier-ast-cves-modular-models-and-authzen-2026.md)
  - [SpiceDB 1.56.2: Security, Embedded Mode, Materialize GA & Spanner/CRDB Fixes (2026)](./spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026.md)
  - [AuthZed SpiceDB Materialize & OpenFGA AuthZEN (2026 Refresh)](./authzed-spicedb-materialize-and-openfga-authzen-2026-refresh.md)

## Executive Summary

By late 2026, the two leading open-source Google Zanzibar / ReBAC engines—**OpenFGA (`v1.21.0+`, CNCF Incubating)** and **SpiceDB (`v1.56.2`, AuthZed)**—have sharpened their architectural divergence around **query-resolution internals** and **operational safety**:

1. **OpenFGA's Transition to `weighted_graph_check` (v2 Check)**: OpenFGA's late-2026 changelog reveals active preparation for a **v2 Check resolution engine** backed by an experimental `weighted_graph_check` solver, adding diagnostic divergence logging (`#3149` for Check; `#3182` for Expand/ListUsers—where v2 is not yet implemented) to flag authorization models whose results could differ upon a future v1 deprecation, fixing a cold-start query-cache bypass in `weighted_graph_check` (`#3086`), and replacing `ListObjects`'s custom `Pipe` with Go native channels (`#2977`) ([openfga/CHANGELOG.md](https://github.com/openfga/openfga/blob/main/CHANGELOG.md), [OpenFGA Releases](https://github.com/openfga/openfga/releases)).
2. **Critical Late-2026 OpenFGA Security Hardening**:
   - **`CVE-2026-55689`**: Omitting `--authn-oidc-audience` when `authn.method=oidc` previously caused OpenFGA to **silently skip JWT `aud` claim validation**, accepting any validly signed token from the trusted issuer regardless of audience. OpenFGA now **refuses to start** if either `authn.oidc.issuer` or `authn.oidc.audience` is missing ([openfga/CHANGELOG.md](https://github.com/openfga/openfga/blob/main/CHANGELOG.md)).
   - **`CVE-2026-55170`**: MySQL identifier comparisons were case-insensitive (diverging from Postgres/SQLite); fixed via **schema migration 008**, which requires a planned maintenance window.
3. **SpiceDB (`v1.56.2`) Consistency & Datastore Lead**: SpiceDB retains a strong production advantage on **ZedToken** (Zookie) snapshot consistency, mature CEL caveats, and native multi-shard datastores (**PostgreSQL, CockroachDB, Google Cloud Spanner, MySQL**), whereas OpenFGA leads on CNCF governance, broader official SDKs (Go, JS, Java, .NET, Python), and lightweight SQLite/Postgres onboarding ([OpenFGA vs SpiceDB 2026](https://faun.dev/toolbox/openfga-vs-spicedb/)).

## Architecture & Evolution

### OpenFGA `weighted_graph_check` vs. SpiceDB Query Planner

- **OpenFGA (`weighted_graph_check`)**: Replaces legacy recursive v1 graph traversal with a weighted-graph model compiled from the authorization DSL to pick lower-cost resolution paths first. When the weighted graph fails to build for an unsupported model construct, OpenFGA logs diagnostics and skips `weighted_graph_check` (`#3149`, [OpenFGA Releases](https://github.com/openfga/openfga/releases)). Notably, **`Expand` and `ListUsers` do not yet have v2 implementations** (`#3182`), meaning mixed-engine parity audits are essential before flipping defaults.
- **SpiceDB (`v1.56.2`)**: Combines its Zanzibar-native **ZedToken** causal-consistency layer (preventing the New Enemy problem on CockroachDB and Spanner) with its distributed query planner and `Materialize` reverse-index service (covered in our earlier `lane4` articles) for high-fanout `LookupResources` / `LookupSubjects` queries ([OpenFGA vs SpiceDB 2026](https://faun.dev/toolbox/openfga-vs-spicedb/)).

## Design Trade-Offs

| Dimension                       | OpenFGA (`v1.21+`)                                                     | SpiceDB (`v1.56.2`)                                        |
| ------------------------------- | ---------------------------------------------------------------------- | ---------------------------------------------------------- |
| Consistency Model               | Eventual / configurable `HIGHER_CONSISTENCY` (no Zookie tokens)        | Native **ZedToken** (Zanzibar New-Enemy protection)        |
| Datastores                      | Postgres, MySQL (needs migration 008), SQLite                          | Postgres, **CockroachDB**, **Google Cloud Spanner**, MySQL |
| Query Engine Status (Late 2026) | Migrating v1 → experimental `weighted_graph_check` (Check only so far) | Mature distributed query planner + Materialize             |
| Governance & SDKs               | CNCF Incubating; official Go/JS/Java/.NET/Python SDKs                  | AuthZed Apache-2.0; gRPC/HTTP + client libs                |
| Operational Gotchas             | `CVE-2026-55689` OIDC startup gate; MySQL migration 008 window         | Higher datastore/cluster operational footprint             |

## Failure Modes & Mitigations

1. **Silent OIDC Audience Bypass (`CVE-2026-55689`)**: Any pre-patch OpenFGA deployment using OIDC without `--authn-oidc-audience` accepts cross-app tokens from the same IdP. Upgrade immediately and verify both `authn.oidc.issuer` and `authn.oidc.audience` are explicitly set in Helm/Nix configs ([openfga/CHANGELOG.md](https://github.com/openfga/openfga/blob/main/CHANGELOG.md)).
2. **MySQL Case-Insensitivity Authorization Confusion (`CVE-2026-55170`)**: Avoid MySQL for OpenFGA (prefer PostgreSQL or SQLite), or schedule a maintenance window for schema migration `008`.
3. **v1 vs. v2 Check Semantics Drift**: Before enabling `weighted_graph_check` in production, run OpenFGA with `#3149`/`#3182` diagnostic logs enabled in staging and verify zero divergence events on your authorization models.
4. **Cold-Start Cache Misses (`#3086`)**: On older builds, a zero invalidation timestamp disabled `weighted_graph_check` query caching; ensure `#3086` is present when benchmarking p99 latency.

## Relevance to `developing-today/code` (`id`, `Launchpad`, `Fleet`, `Super`)

- **Default Recommendation (`SpiceDB` vs. `OpenFGA`)**: For multi-region/distributed **`Fleet` and `Super`** workloads backed by CockroachDB or Spanner where **New-Enemy causal consistency (`ZedToken`)** matters, **SpiceDB (`v1.56.2+`)** remains the primary choice. For single-node / embedded / edge **`id` or homelab** services needing SQLite or simple Postgres with CNCF AuthZEN interop, **OpenFGA (`>= v1.21.0` + `CVE-2026-55689` fix)** is lighter to run—provided OIDC issuer+audience are pinned and `weighted_graph_check` divergence logs are monitored.

## Epistemic Classification

- **Verified Facts**: OpenFGA `weighted_graph_check` diagnostic logging (`#3149`, `#3182`), cache fix (`#3086`), Go channel `ListObjects` (`#2977`), `CVE-2026-55170` (MySQL migration 008), and `CVE-2026-55689` (OIDC issuer/audience startup enforcement) verified directly from [openfga/CHANGELOG.md](https://github.com/openfga/openfga/blob/main/CHANGELOG.md); `OpenFGA v1.21.0` (Sep 20, 2026) and `SpiceDB v1.56.2` (Sep 11, 2026) metadata from [FAUN](https://faun.dev/toolbox/openfga-vs-spicedb/).
- **Editorial / Third-Party Scoring**: Numerical rubric scores (85/100 vs. 80/100) in FAUN's comparison are third-party editorial opinions, not formal benchmarks.
- **Speculation / Open Questions**: Timeline for OpenFGA promoting `weighted_graph_check` to default and extending v2 resolution to `Expand` and `ListUsers`.

## Primary Citations

- [openfga/CHANGELOG.md (`#3149`, `#3182`, `#3086`, `CVE-2026-55170`, `CVE-2026-55689`) — GitHub](https://github.com/openfga/openfga/blob/main/CHANGELOG.md)
- [Releases · openfga/openfga — GitHub](https://github.com/openfga/openfga/releases)
- [OpenFGA vs SpiceDB: Authorization Engines Comparison (2026) — FAUN](https://faun.dev/toolbox/openfga-vs-spicedb/)
