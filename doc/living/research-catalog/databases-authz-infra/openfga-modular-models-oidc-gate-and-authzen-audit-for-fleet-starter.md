# OpenFGA Modular Models, OIDC Audience Gate & AuthZEN Audit for `fleet` (Starter Draft)

- **Slug**: `openfga-modular-models-oidc-gate-and-authzen-audit-for-fleet-starter`
- **Category**: ReBAC Schema Governance & AuthZEN Integration
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [OpenFGA 1.15–Late 2026: Typed Query AST (`Querier`), `CVE-2026-55170`/`55689`, Modular Models & AuthZEN 1.0](./openfga-115-to-late-2026-querier-ast-cves-modular-models-and-authzen-2026.md)
  - [SpiceDB 1.56.2 Security, Embedded Mode, Materialize GA & Spanner/CRDB Fixes (2026)](./spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026.md)
- **Tracking**: `Refs #20785`

## Working Hypothesis

Adopting `fga.mod` modular schemas with `CODEOWNERS` and strict OIDC `issuer` + `audience` validation (`CVE-2026-55689`) makes OpenFGA clean to govern across `fleet`/`super` microservices, while reserving native API calls for contextual-tuple paths that AuthZEN 1.0 does not model.

## Open Questions & Prototype Plan

1. Prototype an `fga.mod` multi-module split across `fleet`, `launchpad`, and `super` and verify `fga model write` in CI.
2. Benchmark `ListObjects` latency with `1.15.0` edge pruning (`#3075`) and SQLite `Querier` (`#3322`) for local/embedded dev.
