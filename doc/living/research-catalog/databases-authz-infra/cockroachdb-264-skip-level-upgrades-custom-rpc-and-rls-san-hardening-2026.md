# CockroachDB v26.4 (v26.4.3, Dec 2026): Skip-Level Annual Upgrades, Custom Internode RPC Preview & RLS/SAN Security Hardening

- **Slug**: `cockroachdb-264-skip-level-upgrades-custom-rpc-and-rls-san-hardening-2026`
- **Category**: Multi-Shard Distributed SQL Databases & Security Hardening
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [CockroachDB v26.4 RLS/SAN Hardening & Custom RPC Canary Starter](./cockroachdb-264-rls-san-hardening-and-rpc-canary-starter.md)
  - [CockroachDB v26.2 LTS, v26.4 GA & Spanner Omni (2026 Refresh)](./cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh.md)
  - [CockroachDB 25.2/25.4 LTS & 26.1 (2025–2026): C-SPANN, Go 1.25 FIPS 140-3 & Isolation Fixes](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

**CockroachDB `v26.4.0`** shipped on **October 26, 2026**—with its latest patch **`v26.4.3`** landing on **December 16, 2026**—introducing two major operational inflection points alongside four high-signal security fixes ([CockroachDB v26.4 Release Notes](https://docs.cockroachlabs.com/docs/releases/v26.4)). First, **`v26.4` establishes skip-level annual `.4` upgrades** (`v26.4` → `v27.4` → `v28.4`), cutting yearly upgrade toil for long-lived clusters. Second, it ships a **Preview custom internode RPC framework** (`--use-new-rpc`) designed by Cockroach Labs to replace **gRPC** for internode traffic and lower cluster CPU overhead. On the security front, `v26.4` closes a **non-admin `LEAKPROOF` UDF Row-Level Security (RLS) bypass**, hardens **SAN-based client certificate mapping**, blocks **`SHOW STATISTICS`/`SHOW HISTOGRAM` metadata leaks** on RLS tables, and builds on **Go 1.26.10** (unaffected by the eMudhra CA compromise).

## 2. Key `v26.4`–`v26.4.3` Changes & Security Hardening

| Area                                  | What Changed in `v26.4` / `v26.4.3`                                                                                                                                                                                                                                                         | Operational Action                                                                                              |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| **Skip-Level Annual Upgrades**        | Clusters on `v26.4` can upgrade directly to `v27.4` → `v28.4`; entering `v26.4` still requires upgrading from **`v26.2` or `v26.3`** ([v26.4 Release Notes](https://docs.cockroachlabs.com/docs/releases/v26.4), [v25.4 Release Notes](https://docs.cockroachlabs.com/docs/releases/v25.4)) | Step `v25.4` clusters through `v26.2`/`v26.3` before landing on `v26.4.3` to unlock annual skip-level cadence   |
| **Custom Internode RPC (Preview)**    | Cockroach Labs custom internode RPC layer replacing gRPC to reduce CPU usage; off by default, opt-in via `--use-new-rpc` **after** finalizing the `v26.4` upgrade ([v26.4 Release Notes](https://docs.cockroachlabs.com/docs/releases/v26.4))                                               | Benchmark CPU & tail latency in staging only after `cluster.preserve_downgrade_option` / finalization completes |
| **RLS `LEAKPROOF` UDF Fix**           | Closed RLS bypass where non-admin users could define `LEAKPROOF` UDFs; `LEAKPROOF` now requires admin role, and existing non-admin `LEAKPROOF` UDFs emit warnings                                                                                                                           | Audit existing UDF definitions before upgrading multi-tenant RLS schemas                                        |
| **SAN Client Cert Auth Hardening**    | Hardened `security.client_cert.san_required.enabled` so non-privileged users must be explicitly bound via HBA `map` (`server.identity_map.configuration`) or exact `SUBJECT` DN                                                                                                             | Verify `server.identity_map.configuration` mappings for all non-admin mTLS client certs prior to rollout        |
| **RLS Stats & Function Rename Gates** | Blocked `SHOW STATISTICS`/`SHOW HISTOGRAM` for RLS-restricted users; `CREATE STATISTICS`/`ANALYZE` on RLS tables now requires `SELECT` + `MAINTAIN`; `ALTER FUNCTION/PROCEDURE ... RENAME` requires schema `CREATE` privilege                                                               | Grant explicit `MAINTAIN` to telemetry/maintenance roles running `ANALYZE` on RLS-protected tables              |
| **Runtime & CA Baseline**             | Built on **Go 1.26.10**; confirmed unaffected by the eMudhra CA compromise ([v26.4 Release Notes](https://docs.cockroachlabs.com/docs/releases/v26.4))                                                                                                                                      | Standardize on `v26.4.3` (Dec 16, 2026) as the late-2026 patch floor                                            |

## 3. Trade-Offs & Failure Modes

- **No Direct `v25.4` → `v26.4` Jump**: Skip-level upgrades begin _with_ `v26.4` forward (`v26.4` → `v27.4`); attempting to jump straight from `v25.4` to `v26.4` is unsupported and requires stepping through `v26.2` or `v26.3`.
- **Preview RPC Rollback Constraint**: Because `--use-new-rpc` is only enabled after finalizing the `v26.4` upgrade and remains in Preview, do not flip it blindly across production clusters without validating internode TLS/mTLS telemetry and memory/CPU deltas in a staging cluster.
- **Silent Breakage of Unmapped mTLS Roles**: Clusters relying on implicit SAN matching for non-privileged application users will see connection rejections once `security.client_cert.san_required.enabled` hardening is active unless explicit HBA `map` entries or exact `SUBJECT` DNs are provisioned.

## 4. Concrete Relevance to `developing-today/code` (`fleet`, `super` & `id`)

- **Multi-Tenant RLS Safety Floor**: Any `fleet` or `id` deployment using PostgreSQL/CockroachDB Row-Level Security plus mTLS client certs should treat **`v26.4.3`** as the minimum CockroachDB baseline so `LEAKPROOF` UDF bypasses, `SHOW HISTOGRAM` side-channels, and loose SAN bindings are closed by default.
- **Lower Control-Plane CPU on Homelab/Cloud Clusters**: Once `v26.4.3` is finalized on staging, benchmarking `--use-new-rpc` on our Threadripper cluster directly tests whether replacing gRPC internode overhead reclaims meaningful CPU headroom for co-located SpiceDB and application workloads.

## 5. Verification & Epistemic Notes

- **Verified Facts**: `v26.4.0` release date (October 26, 2026), `v26.4.3` release date (December 16, 2026), Go `1.26.10` build & eMudhra CA status, skip-level annual `.4` upgrade policy (`v26.2`/`v26.3` prerequisite to reach `v26.4`), `--use-new-rpc` Preview custom internode RPC replacing gRPC post-finalization, `LEAKPROOF` UDF admin requirement, `security.client_cert.san_required.enabled` HBA `map`/`SUBJECT` DN enforcement, RLS `SHOW STATISTICS`/`SHOW HISTOGRAM`/`ANALYZE` `MAINTAIN` restrictions, and `ALTER FUNCTION/PROCEDURE ... RENAME` schema `CREATE` gate are verified directly from `docs.cockroachlabs.com`.
