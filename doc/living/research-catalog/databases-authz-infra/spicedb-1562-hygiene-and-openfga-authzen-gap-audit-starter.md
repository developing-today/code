# Starter Draft: SpiceDB v1.56.2 Credential Hygiene & OpenFGA AuthZEN 1.0 Gap Audit for Fleet & Super

- **Slug**: `spicedb-1562-hygiene-and-openfga-authzen-gap-audit-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b055`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [AuthZed SpiceDB v1.53–v1.56.2 (Materialize GA & Trace Fix) & OpenFGA AuthZEN 1.0 Interop (Late-2026 Refresh)](./authzed-spicedb-materialize-and-openfga-authzen-2026-refresh.md)

## Open Questions to Verify in Next Pass

1. **SpiceDB `v1.56.2+` Env-Var Secret Audit**: Confirm every SpiceDB / CockroachDB manifest in Fleet injects datastore URIs strictly via Kubernetes Secret env vars (never CLI flags) and verify trace scrubbing.
2. **Self-Hosted Materialize / Query Planner Tracking**: Monitor when SpiceDB's distributed query planner (`v1.53+`) graduates out of experimental for self-hosted `LookupResources` performance.
