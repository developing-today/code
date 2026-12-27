# CockroachDB v26.4 RLS/SAN Hardening & Custom RPC Canary (Starter Draft)

- **Slug**: `cockroachdb-264-rls-san-hardening-and-rpc-canary-starter`
- **Category**: Distributed SQL Operations & Security Hardening
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [CockroachDB v26.4 (v26.4.3, Dec 2026): Skip-Level Annual Upgrades, Custom Internode RPC Preview & RLS/SAN Security Hardening](./cockroachdb-264-skip-level-upgrades-custom-rpc-and-rls-san-hardening-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Establish the `v26.4.3` security and upgrade checklist for `fleet` and staging clusters:

1. **RLS & mTLS Pre-Flight**: Audit non-admin `LEAKPROOF` UDFs, verify `server.identity_map.configuration` HBA maps for `security.client_cert.san_required.enabled`, and grant `MAINTAIN` to telemetry roles running `ANALYZE` on RLS tables.
2. **Post-Finalization RPC Benchmark**: After stepping through `v26.2`/`v26.3` and finalizing `v26.4.3`, measure staging CPU and p99 latency with `--use-new-rpc` enabled vs. default gRPC.
