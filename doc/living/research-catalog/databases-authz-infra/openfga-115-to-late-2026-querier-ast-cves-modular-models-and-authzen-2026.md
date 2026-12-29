# OpenFGA 1.15–Late 2026: Typed Query AST (`Querier`), `CVE-2026-55170`/`55689`, Modular Models & AuthZEN 1.0

- **Slug**: `openfga-115-to-late-2026-querier-ast-cves-modular-models-and-authzen-2026`
- **Category**: Zanzibar ReBAC Authorization, AuthZEN Interop & Storage Engine Hardening
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [OpenFGA Modular Models, OIDC Audience Gate & AuthZEN Audit for `fleet` Starter](./openfga-modular-models-oidc-gate-and-authzen-audit-for-fleet-starter.md)
  - [OpenFGA (CNCF Incubating 2025–2026) vs. SpiceDB & AuthZEN](./openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026.md)
  - [SpiceDB 1.56.2 Security, Embedded Mode, Materialize GA & Spanner/CRDB Fixes (2026)](./spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Across **2026** (`v1.11.3` → `v1.15.0` → late-2026 `main`), **OpenFGA** shipped major security hardening, a structured SQL query engine foundation, multi-team modular DSL modeling, and an experimental **OpenID AuthZEN 1.0** interoperability layer ([openfga/CHANGELOG.md](https://github.com/openfga/openfga/blob/main/CHANGELOG.md), [OpenFGA AuthZEN Docs — Sep 28, 2026](https://openfga.dev/docs/interacting/authzen), [OpenFGA Modular Models](https://openfga.dev/docs/modeling/modular-models)). Most critically for production operators, two CVEs closed silent authorization bypasses: **`CVE-2026-55689`** (omitting `--authn-oidc-audience` silently skipped JWT `aud` verification; OpenFGA now refuses to start unless both `authn.oidc.issuer` and `authn.oidc.audience` are set) and **`CVE-2026-55170`** (MySQL case-insensitive identifier matching fixed via schema migration `008`, requiring a maintenance window).

## 2. Architecture & Engine Changes (2026)

| Area                                | Concrete 2026 Change                                                                                                                                                                                                                  | Operational Impact                                                                                                                                                                   |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Typed Query AST & `Querier`**     | Added typed query AST + `Querier` interface (`#3316`) and SQLite `Querier` implementation (`#3322`) ([CHANGELOG.md](https://github.com/openfga/openfga/blob/main/CHANGELOG.md))                                                       | Lays groundwork for SQL pushdown optimizations; breaking for Go library embeds implementing custom `RelationshipTupleReader` (returning `nil` is safe but opts out of optimizations) |
| **Graph Pruning & `v2` Resolution** | `1.15.0` added edge pruning in `ListObjects` (`#3075`); diagnostic `InfoLevel` logs in `weighted_graph_check` (`#3149`, `#3182`, `#3254`) flag models where `v2` resolution differs from `v1`                                         | Measurable latency reduction on large models; surfaces future `v1`-deprecation impact ahead of cutover                                                                               |
| **Reliability & Validation Fixes**  | Fixed malformed `RelationReference` panic and silent degraded nil weighted graph (`#3262`); fixed bounded tuple-reader semaphore leak (`#3106`), `Check` stream deadlock (`#3111`), and saturated-pool cancelation deadlock (`#3255`) | Breaking for already-persisted malformed models (now fail with `ErrInvalidModel` on cache miss instead of running degraded)                                                          |
| **Modular Models (`fga.mod`)**      | Multi-file DSL split via `module` keyword + single-extension-per-file type extensions, deployed via `fga model write --file fga.mod` ([Modular Models](https://openfga.dev/docs/modeling/modular-models))                             | Maps directly to GitHub/Gitea `CODEOWNERS` so separate service teams own their authorization slices independently                                                                    |

## 3. Experimental AuthZEN 1.0 API & Gaps

Enabled via `openfga run --experimentals=authzen --authzen-base-url=https://...`, OpenFGA maps **Subject → User (`type:id`)**, **Resource → Object (`type:id`)**, **Action → Relation**, **Evaluation → `Check`**, **Evaluations → `BatchCheck`**, **Subject Search → `ListUsers`**, **Resource Search → `ListObjects`**, and **Properties → Conditions/Context** ([OpenFGA AuthZEN](https://openfga.dev/docs/interacting/authzen)):

- **Multi-Tenant Path Adaptation**: All endpoints are prefixed with `/stores/{store_id}/` (e.g., `/stores/{store_id}/access/v1/evaluation`, `/.well-known/authzen-configuration/{store_id}`).
- **Model Pinning Extension**: Because AuthZEN 1.0 lacks model-version pinning, OpenFGA adds the proprietary `Openfga-Authorization-Model-Id` request header.
- **Key Gaps**: AuthZEN does **not** support **Contextual Tuples** (workloads relying on ephemeral request-time tuples must call the native OpenFGA API), and PDP discovery does not yet emit `signed_metadata` or capability URNs.

## 4. Concrete Relevance to `developing-today/code`

- **`fleet`, `super` & `launchpad` AuthZ Gate**: If evaluating OpenFGA alongside SpiceDB, enforce startup assertions that both `authn.oidc.issuer` and `authn.oidc.audience` are configured (`CVE-2026-55689`), stick to PostgreSQL/SQLite over MySQL (`CVE-2026-55170`), and organize multi-service schemas with `fga.mod` + `CODEOWNERS`.
- **AuthZEN vs. Native API**: Use AuthZEN for standard gateway/PEP checks (Envoy/MCP/RAG authorization), but retain the native OpenFGA API wherever ephemeral contextual tuples or strict model-ID pinning are required.

## 5. Primary Citations

- [openfga/openfga CHANGELOG.md (`v1.11.3`–`v1.15.0`–late 2026)](https://github.com/openfga/openfga/blob/main/CHANGELOG.md)
- [Using the AuthZEN Interoperability API with OpenFGA (Sep 28, 2026)](https://openfga.dev/docs/interacting/authzen)
- [OpenFGA Modular Models (`fga.mod`) Documentation](https://openfga.dev/docs/modeling/modular-models)
