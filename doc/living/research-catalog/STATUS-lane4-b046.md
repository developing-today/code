# Research Library Status — Lane 4 Batch 046 (`research-library-lane4-b046-v1`)

- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch ID**: `research-library-lane4-b046-v1`
- **Base Commit**: `e34b54541bde4223dbce59f1ab476a9fcdf3e1f3`
- **Date**: 2026-12-23
- **Issue Reference**: `Refs #20785`
- **Next Scheduled Batch**: `lane4-b047`

## Delivered Files (7 Files — 100% File-Disjoint)

### `r2` Deep Dives (3)

1. [Neon Serverless Postgres (2025–2026): Rust Pageserver, Paxos Safekeeper WAL, Tenant Sharding, gRPC Page API, and Databricks Lakebase](./databases-authz-infra/neon-serverless-postgres-2025-2026-rust-pageserver-paxos-safekeeper-sharding-grpc-page-api-and-databricks-lakebase-2026.md)
2. [Istio Ambient Mesh (`1.30`–`1.32.2`, 2025–2026): Rust `ztunnel`, Weighted Waypoint Canaries, `agentgateway`, Trust-Domain AuthZ, and FIPS 140-3](./databases-authz-infra/istio-ambient-mesh-130-to-132-2-2025-2026-rust-ztunnel-weighted-waypoint-canaries-agentgateway-trust-domain-authz-and-fips-140-3-2026.md)
3. [`rqlite` (`v9.0`–`v10.10.2`, 2025–2026): Raft-Replicated SQLite, CDC, Non-Blocking Snapshots, Deterministic Seeding, and Security Hardening](./databases-authz-infra/rqlite-v9-to-v10-10-2-2025-2026-raft-replicated-sqlite-cdc-non-blocking-snapshots-deterministic-seeding-and-security-hardening-2026.md)

### `r1` Starter Drafts (3 — Bidirectionally Cross-Linked)

1. [Neon Pageserver vs. CloudNativePG & LINSTOR for Branching Postgres on Talos and Cloudflare R2 (2026)](./databases-authz-infra/neon-pageserver-vs-cloudnativepg-and-linstor-for-branching-postgres-on-talos-and-r2-2026.md)
2. [Istio Ambient `1.32` `ztunnel` & `agentgateway` vs. Cilium `1.20` Gateway API & SPIRE on Talos Linux (2026)](./databases-authz-infra/istio-ambient-132-ztunnel-and-agentgateway-vs-cilium-120-gateway-api-and-spire-on-talos-2026.md)
3. [`rqlite` `v10.10.2` CDC & Raft SQLite vs. Turso MVCC and `etcd` for Fleet & Homelab Control State (2026)](./databases-authz-infra/rqlite-v10-10-2-cdc-and-raft-sqlite-vs-turso-mvcc-and-etcd-for-fleet-and-homelab-control-state-2026.md)

### Batch Status Tracker (1)

1. `doc/living/research-catalog/STATUS-lane4-b046.md` (this file)

## Verification Checklist

- [x] Verified zero catalog overlap across `doc/living/research-catalog/` for Neon, Istio Ambient Mesh, and `rqlite`.
- [x] All relative Markdown links validated against `origin/main` + batch additions.
- [x] `git diff --cached --check` clean (no whitespace errors).
- [x] DCO sign-off (`Signed-off-by: Drew Pope <drewrypope@gmail.com>`) and additive `Refs #20785`.
- [x] `git apply --check` clean against `e34b54541bde4223dbce59f1ab476a9fcdf3e1f3` and `sha256sum -c SHA256SUMS` verified.
