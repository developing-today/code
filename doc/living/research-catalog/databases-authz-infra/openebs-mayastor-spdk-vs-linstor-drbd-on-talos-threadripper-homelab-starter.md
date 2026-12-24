# Starter Draft: OpenEBS Mayastor (SPDK NVMe-oF) vs. LINSTOR/DRBD on Talos Threadripper Homelab

- **Slug**: `openebs-mayastor-spdk-vs-linstor-drbd-on-talos-threadripper-homelab-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (Starter Draft)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Related Items**: [`openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md`](./openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md)
- **Tracking**: `Refs #20785`

## Goal

Benchmark OpenEBS Mayastor (`repl: 3`, `local: true`, `iova-mode=pa`, `initContainers.enabled: false`) against Piraeus/LINSTOR/DRBD `9.3` on our Talos Linux Threadripper homelab cluster, measuring 4K random `fio` IOPS, p99 latency, CFS throttling behavior, idle power draw, and node-drain recovery time.

## Open Questions for `r2` Promotion

1. How many watts of idle power do 2 continuously polling SPDK cores per node add on Threadripper vs. interrupt-driven kernel DRBD `9.3`?
2. Can Talos + Flux CD automate safe `kubectl mayastor cordon/drain` upgrades without risking multi-replica eviction?
3. Does Mayastor's `local: true` NVMe-TCP read path materially improve `CloudNativePG` WAL/query latency over LINSTOR/DRBD?
