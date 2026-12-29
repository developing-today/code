# Research Library Status — Lane 4 (`databases-authz-infra`), Batch 051

- **Batch ID**: `research-library-lane4-b051-v1`
- **Date**: `2026-12-23`
- **Base Commit**: `cb3086a3c6690cac6cacf6cf97c15e1457ff0f56`
- **Tracking**: `Refs #20785`
- **Scope**: Local-First Postgres Sync Engines (Zero, PowerSync) & Kubernetes/Talos/LINSTOR Bare-Metal Cloud Platforms (Cozystack)

## Completed in Batch 051

| Artifact                                                                                                                                                                                                                                                                             | Tier | Topic                                                                                                                                            |
| :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--- | :----------------------------------------------------------------------------------------------------------------------------------------------- |
| [`rocicorp-zero-v10-june-2026-zql-zero-cache-server-authoritative-mutators-and-postgres-sync-vs-electricsql-powersync-2026.md`](./databases-authz-infra/rocicorp-zero-v10-june-2026-zql-zero-cache-server-authoritative-mutators-and-postgres-sync-vs-electricsql-powersync-2026.md) | `r2` | Rocicorp Zero `v1.0` (Jun 2026): ZQL, `zero-cache` Replication Manager + View Syncers, server-authoritative mutators vs. ElectricSQL & PowerSync |
| [`powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md`](./databases-authz-infra/powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md)                             | `r2` | PowerSync `2025`–`2026`: SQLite-first Sync Streams, OPFS Web VFS, Rust sync client, `SQLite3MultipleCiphers` encryption                          |
| [`cozystack-v031-to-v160-2025-2026-cncf-sandbox-bare-metal-cloud-cozypkg-talos-tenant-workers-kubevirt-and-linstor-2026.md`](./databases-authz-infra/cozystack-v031-to-v160-2025-2026-cncf-sandbox-bare-metal-cloud-cozypkg-talos-tenant-workers-kubevirt-and-linstor-2026.md)       | `r2` | Cozystack `v0.31`–`v1.6.0` (CNCF Sandbox): `cozypkg`, Talos tenant workers, tenant OIDC, `SecurityGroup` API, KubeVirt + LINSTOR + Kube-OVN      |
| [`starter-rocicorp-zero-v10-self-hosted-zero-cache-and-server-authoritative-mutators-2026.md`](./databases-authz-infra/starter-rocicorp-zero-v10-self-hosted-zero-cache-and-server-authoritative-mutators-2026.md)                                                                   | `r1` | Starter: Rocicorp Zero `v1.0` self-hosted `zero-cache` & server-authoritative mutators                                                           |
| [`starter-powersync-sqlite-sync-streams-and-opfs-offline-first-architecture-2026.md`](./databases-authz-infra/starter-powersync-sqlite-sync-streams-and-opfs-offline-first-architecture-2026.md)                                                                                     | `r1` | Starter: PowerSync SQLite Sync Streams & OPFS offline-first architecture                                                                         |
| [`starter-cozystack-v160-talos-kubevirt-linstor-bare-metal-private-cloud-evaluation-2026.md`](./databases-authz-infra/starter-cozystack-v160-talos-kubevirt-linstor-bare-metal-private-cloud-evaluation-2026.md)                                                                     | `r1` | Starter: Cozystack `v1.6.0` Talos + KubeVirt + LINSTOR bare-metal private cloud evaluation                                                       |

## Audit & Hygiene

- File-disjoint additive batch (7 new files, 0 modifications to existing files).
- Bidirectional `r2` <-> `r1` links and cross-links to ElectricSQL `v1.5`, KubeVirt `v1.10`, CloudNativePG `1.30`, IncusOS/Talos/XCP-ng, Cilium `1.20`, and Neon Pageserver verified.
- `git diff --cached --check` clean; `git apply --check` clean against `cb3086a3c6690cac6cacf6cf97c15e1457ff0f56`.

## Queued for Next Batch (`lane4-b052`)

1. **SpiceDB (`v1.46`–`v1.5x`, `2025`–`2026`) Dedicated Deep Dive**: Expiring relationships, ZedTokens consistency vs. OpenFGA, Spanner/CockroachDB datastore tuning, and AI/RAG authorization patterns.
2. **Cedar (`4.x`, AWS Verified Permissions / Open-Source) vs. OPA/Rego & Zanzibar ReBAC**: Policy-as-code ABAC/RBAC formal verification (SMT/Lean) paired with ReBAC relationship stores.
3. **XCP-ng `8.3` LTS & XOSTOR (LINSTOR/DRBD) `2025`–`2026` Dedicated Refresh**: Xen Orchestra 6, XOSTOR production hardening, and comparison vs. Cozystack `v1.6` & IncusOS.
