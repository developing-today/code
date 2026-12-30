# Neon Pageserver vs. CloudNativePG & LINSTOR for Branching Postgres on Talos and Cloudflare R2 (2026)

- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Stage**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Batch**: `research-library-lane4-b046-v1`
- **Last Verified**: 2026-12-23
- **Issue Reference**: `Refs #20785`

## Scope & Motivation

Paired with [Neon Serverless Postgres (2025–2026)](./neon-serverless-postgres-2025-2026-rust-pageserver-paxos-safekeeper-sharding-grpc-page-api-and-databricks-lakebase-2026.md), this starter evaluates how to achieve fast copy-on-write PostgreSQL branching for CI/PR previews and `super`/`launchpad` dev workflows: hosted Neon/Lakebase vs. self-hosted **CloudNativePG + LINSTOR/DRBD ZFS/LVM thin snapshots** on our Talos Linux homelab with Cloudflare R2 WAL archiving.

## Key Questions for `r2` Promotion

1. **Snapshot Branching Latency & Storage Overhead**: Compare Neon's LSM delta/image layers against ZFS/LVM thin-provisioned LINSTOR VolumeSnapshots cloned by CloudNativePG `1.30`.
2. **Cloudflare R2 Compatibility**: Test Neon Pageserver's S3 backend (`moto`/dumb-blob assumptions) vs. Barman Cloud / CNPG WAL archiving against Cloudflare R2 egress and checksum behavior.
3. **Edge Connectivity**: Compare Neon's TypeScript WebSocket/HTTP serverless driver with Cloudflare Hyperdrive + standard PostgreSQL behind WireGuard/Cloudflare Tunnel.
4. **Operational Complexity**: Quantify pod count, upgrade cadence (forked Postgres vs. upstream Postgres 17/18), and recovery drills on Talos.

## Cross-Links

- **Parent `r2` Deep Dive**: [Neon Serverless Postgres (2025–2026): Rust Pageserver, Paxos Safekeeper WAL, Tenant Sharding & Databricks Lakebase](./neon-serverless-postgres-2025-2026-rust-pageserver-paxos-safekeeper-sharding-grpc-page-api-and-databricks-lakebase-2026.md)
- **Related Lane 4 Note**: [CloudNativePG 1.28–1.30 (2025–2026)](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
