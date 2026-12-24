# Starter: KubeVirt VM Live Migration with LINSTOR/DRBD and Kube-OVN on Talos (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `databases-authz-infra` (Lane 4, Batch 050)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Deep Dive (`r2`)**: [KubeVirt (`v1.5`–`v1.10.0`) Deep Dive](./kubevirt-v15-to-v110-2025-2026-multi-hypervisor-hal-tdx-cbt-c-monitor-and-talos-linstor-live-migration-2026.md)

## When to Use This Pattern

Use KubeVirt **`v1.10.0+`** on **Talos Linux (`v1.13+`)** when you need legacy or appliance VMs managed through the same Kubernetes GitOps, RBAC, and CSI storage plane as containers — with ~2 MiB per-VM monitor overhead and live migration across bare-metal nodes.

## Minimal Stack Checklist

1. **Immutable OS**: Provision Talos `v1.13+` bare-metal nodes with KVM hardware virtualization enabled.
2. **IP-Preserving CNI**: Deploy **Kube-OVN** (or Multus L2 bridge) rather than default bridge-only pod networking so VM IPs survive live migration intact. Use `passt` for unprivileged pod-network VMs that do not require raw bridge access.
3. **RWX Replicated Block Storage**: Deploy **LINSTOR Operator `2.11.0+`** + CSI `1.11.3+` (with DRBD thin-LVM, `nri-volume-qos` to prevent noisy-neighbor VM I/O, and `maxConcurrentEvacuations` for safe node drains) or **OpenEBS Mayastor NVMe-oF** ([Mayastor vs. LINSTOR](./openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md)).
4. **KubeVirt + CDI + Backups**: Install KubeVirt `v1.10.0+` and CDI (`DataVolume`); enable **Changed Block Tracking (CBT)** for incremental VM backups and CSI snapshots for Velero/CloudCasa disaster recovery.

## Verification Gates

- Run `kubectl get kubevirt.kubevirt.io/kubevirt -n kubevirt` (`PHASE: Deployed`) and start a test VM backed by an RWX LINSTOR `DataVolume`.
- Trigger a live migration (`virtctl migrate <vmi>`) while running a continuous ping/SSH session into the guest; verify zero IP change and sub-second pause.
