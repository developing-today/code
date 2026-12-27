# Starter Draft: `CloudNativePG 1.30` with `pgvector` Image Catalog & LINSTOR on Talos Homelab

- **Status**: `r1` (Starter Draft — Queued for Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
  - [kubernetes-135-in-place-resize-and-gateway-api-migration-for-talos.md](./kubernetes-135-in-place-resize-and-gateway-api-migration-for-talos.md)

## Goal

Design a production-hardened **CloudNativePG `1.30`** deployment on our Talos Threadripper cluster serving `Fleet`, `Super`, and `SpiceDB`—using `Lease` failover, `DatabaseRole` CRDs, OCI `pgvector` Image Catalog extensions, and Barman Cloud S3/R2 backups.

## Open Questions for `r2`

1. Should CNPG PVCs use local NVMe (`OpenEBS LocalPV` / 1-replica LINSTOR) to avoid double-replication write amplification with synchronous Postgres streaming?
2. How should GitOps enforce the `>= 1.29.2` / `1.30.0` floor (`CVE-2026-44477` remediation) and Barman Cloud plugin version lockstep?
3. Does CNPG `1.30` support zero-restart memory resizing with Kubernetes `1.35` in-place pod resize?
