# SpiceDB v1.56.2 Trace Hygiene & Embedded Mode Evaluation for Fleet (Starter Draft)

- **Slug**: `spicedb-1562-trace-hygiene-and-embedded-mode-for-fleet-starter`
- **Category**: Authorization Security & CI Testing
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [AuthZed SpiceDB v1.54–v1.56.2 & Materialize GA: Embedded Mode, GHSA-jf7w-wx43-32gc & Datastore Fixes (Late 2026 Refresh)](./spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Adopt SpiceDB `>= v1.56.2` and Operator `>= v1.27.0` safety baselines for `fleet` and `super`:

1. **Zero CLI-Arg Secrets (`GHSA-jf7w-wx43-32gc`)**: Enforce environment-variable secret injection for all SpiceDB datastore URIs and audit OpenTelemetry trace scrubbers.
2. **Embedded CI Tests**: Prototype `v1.56.0` in-process embedded SpiceDB + YAML validation files for sub-second schema regression tests.
