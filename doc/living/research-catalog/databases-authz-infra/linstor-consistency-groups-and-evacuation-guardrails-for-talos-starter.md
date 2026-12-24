# LINSTOR Consistency Groups & Max-Concurrent-Evacuation Guardrails for Talos (Starter Draft)

- **Slug**: `linstor-consistency-groups-and-evacuation-guardrails-for-talos-starter`
- **Category**: Kubernetes Block Storage & Homelab Operations
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [LINSTOR 1.35.2, DRBD 9.3.4 / 9.2.20 & Piraeus Operator 2.11 (Late 2026 Refresh)](./linstor-1352-drbd-934-piraeus-211-consistency-groups-qos-and-rwx-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Harden Piraeus `2.11` (`LINSTOR 1.35.2` / `CSI 1.13.1` / `DRBD 9.3.4`) on our Talos Threadripper cluster:

1. **Multi-PVC Crash Consistency**: Apply `linstor.csi.linbit.com/consistency-group` to stateful workloads with separate data and WAL volumes.
2. **Evacuation & QoS Limits**: Configure `maxConcurrentEvacuations: 1` and baseline per-volume I/O QoS classes so maintenance drains and noisy VMs never saturate cluster NVMe links.
