# Longhorn v1.13 SPDK Interrupt Mode vs LINSTOR/DRBD 9.3 and Mayastor on Talos (Starter Draft)

- **Slug**: `longhorn-v113-spdk-interrupt-mode-vs-linstor-drbd-and-mayastor-on-talos-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter draft — queued for `r2` homelab benchmark)
- **Created**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related Articles**:
  - [Longhorn v1.8–v1.13.1 SPDK V2 Data Engine, Interrupt Mode & Talos Linux](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md)
  - [OpenEBS Mayastor SPDK NVMe-oF on Talos Linux vs LINSTOR/DRBD](./openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md)
  - [CloudNativePG 1.30 with pgvector and LINSTOR on Talos Homelab](./cloudnativepg-130-with-pgvector-and-linstor-on-talos-homelab.md)

## Research Questions for `r2`

1. **Idle Power & CPU Overhead**: Measure wall-power draw and CPU utilization of Longhorn `v1.13.1` V2 Full Interrupt Mode (2-core mask: 1 admin + 1 I/O) vs. OpenEBS Mayastor polling vs. LINSTOR/DRBD `9.3` on the Threadripper Talos homelab.
2. **IOMMU Group Verification**: Audit NVMe PCIe IOMMU group isolation on Threadripper nodes before binding `vfio-pci` for Longhorn V2 block-type disks.
3. **Cloudflare R2 Backup Throughput**: Benchmark Longhorn V1/V2 incremental change-block backup and restore throughput against Cloudflare R2 with backup-only encryption enabled.
