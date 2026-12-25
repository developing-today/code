# IncusOS + LINSTOR vs. Talos Linux & XCP-ng for Threadripper Homelab

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`lane4-b047`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`

## Core Question

How does **Incus `7.8` on IncusOS** (backed by LINSTOR/DRBD + OVN) compare against **Talos Linux** (bare-metal Kubernetes) and **XCP-ng** (Xen hypervisor + XOSTOR/LINSTOR) as the base OS layer for a Threadripper homelab cluster?

## Key Comparison Points (`r1` -> `r2`)

1. **Hardware Fit**: Threadripper meets IncusOS's `x86-64-v3` + UEFI Secure Boot + TPM 2.0 floor, whereas older Xeon E5 v1/v2 nodes remain on XCP-ng or standard Linux + Incus.
2. **Workload Density**: IncusOS runs LXC, OCI, and KVM VMs natively (including nested Talos Kubernetes clusters and GPU/PCI-passthrough NixOS builder VMs using `7.8`'s IOMMU group checks), whereas Talos is strictly Kubernetes-first.
3. **Storage & Networking Convergence**: Incus `7.8`'s improved LINSTOR driver (delayed diskless detach, controller free-space cache) + per-direction OVN ACLs + `incusos_*` metrics make it a strong candidate for unified LINSTOR homelab storage.

## Related Research

- Primary deep dive: [Incus (`7.8`, Dec 2026) & IncusOS (2025–2026)](./incus-78-and-incusos-2025-2026-immutable-hypervisor-linstor-driver-ovn-acls-and-routed-networks-2026.md)
- Talos & LINSTOR companions: [OpenEBS Mayastor SPDK vs. LINSTOR/DRBD on Talos](./openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md) and [Kubernetes `1.35` (Timbernetes)](./kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md)
