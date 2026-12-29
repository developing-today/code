# Incus (`7.8`, Dec 2026) & IncusOS (2025–2026): Immutable API-Driven Hypervisor, LINSTOR Storage Driver, Per-Direction OVN ACLs & Managed Routed Networks

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`lane4-b047`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Linux Containers — Incus News (`Incus 7.8`, Dec 18, 2026)](https://linuxcontainers.org/incus/news/)
  - [Stéphane Graber — Introducing IncusOS (Nov 7, 2025)](https://stgraber.org/2025/11/07/introducing-incusos/)
  - [Phoronix — IncusOS Announced as Immutable Linux OS With ZFS (Nov 7, 2025)](https://www.phoronix.com/news/Incus-IncusOS-Announced)

## Executive Summary

**Incus**—the Linux Containers community fork of LXD—reached **`Incus 7.8` on December 18, 2026**, unifying **LXC system containers**, **OCI (Docker) containers**, and **QEMU/KVM virtual machines** behind a single clustered API. Paired with **IncusOS** (announced GA Nov 7, 2025)—an immutable, shell-less, A/B-partitioned Linux host enforcing **UEFI Secure Boot + TPM 2.0**—Incus now offers a Talos-like operational model for mixed VM + container homelabs while integrating natively with **LINSTOR/DRBD**, Ceph, ZFS, and OVN.

## Incus `7.8` (Dec 18, 2026) Engineering & Hardening Highlights

1. **LINSTOR Storage Driver Upgrades**: Directly relevant to LINBIT/DRBD clusters, `7.8` accelerated clone/sync completion polling, introduced **delayed diskless resource detachment** (flushed cleanly on daemon stop), switched to the **LINSTOR controller free-space cache**, and added explicit device-appearance waits—reducing churn during rapid VM/container lifecycle operations.
2. **Managed `routed` Network Type**: Adds a first-class `routed` network preset encapsulating subnets, parent interface, VLAN, VRF, and host routing tables with automatic IPv4/IPv6 allocation, eliminating repetitive per-NIC routing boilerplate.
3. **Per-Direction OVN ACLs & PKI Hardening**:
   - OVN Network ACLs are now enforced **per direction** (traffic between two NICs must satisfy both egress and ingress rules), and NIC default ACL actions must match network defaults.
   - Restricted projects without `restricted.networks.subnets` can no longer configure external OVN routes, forwards, load balancers, or external NIC addresses (selective opt-ins added via `restricted.migrations.servers` and `restricted.networks.peers`).
   - Once a remote stores a server certificate, the client pins strictly to it; expired CRLs in PKI mode reject all CA-issued certificates until refreshed; `incus remote add` with a token always verifies the server cert.
4. **Operational Safety Caps & PCI/SR-IOV Reliability**:
   - Snapshot and live-migration temporary overlays are bounded to **20% of disk and 80% of free space** (aborting migration and pausing guest as a last resort rather than exhausting host storage).
   - Objects are capped at 1,000 config keys / 1,000 devices; concurrent backup/export compression is capped at 50% of host CPUs; VMs are capped at 16 dirty bitmaps per disk; `can_edit` is now enforced for NVRAM reads, copying/publishing, and attaching custom volumes.
   - PCI/SR-IOV passthrough avoids redundant driver unbind/rebind cycles and pre-validates viable IOMMU groups; `/internal/debug/locks` aids daemon contention debugging.
5. **Unified `incusos_*` Telemetry**: Incus `7.8` exposes host-level `incusos_*` metrics directly through Incus's cached metrics endpoint so a single metrics certificate monitors both hypervisor and OS.

## IncusOS Architecture & Hardware Constraints

Modeled on modern appliance OSes (comparable to **Talos Linux** for Kubernetes), **IncusOS** eliminates local shells and package managers:

- **Control Plane**: Configured exclusively over the Incus API using TLS client certificates or external **OIDC** (e.g., Kanidm).
- **Atomic Updates & Storage**: Uses A/B root partitions for rollback-safe upgrades and defaults to **ZFS** for local pools.
- **Strict Hardware Floor**: Requires **UEFI Secure Boot**, a hardware **TPM 2.0** module (software-TPM support for older servers is tracked in `lxc/incus-os#370`), and **`x86-64-v3`** CPUs (Intel Xeon E5 v3+ or modern AMD EPYC/Threadripper; Xeon E5 v1/v2 cannot boot IncusOS).

## Relevance to `developing-today/code`

On a modern **Threadripper homelab cluster** (which natively satisfies `x86-64-v3` and TPM 2.0), **Incus `7.8` + IncusOS + LINSTOR** provides a compelling middle ground between **XCP-ng** (heavy Xen hypervisor) and **Talos Linux** (pure Kubernetes): it can host Talos/K8s VMs, NixOS dev VMs, and lightweight OCI/LXC workloads on the same LINSTOR-backed fabric with a single OIDC-authenticated API.

## Related Research

- Starter synthesis: [IncusOS + LINSTOR vs. Talos Linux & XCP-ng for Threadripper Homelab](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md)
- Talos & K8s infra: [Kubernetes `1.35` (Timbernetes)](./kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md), [Cilium `1.18`–`1.20` & Tetragon `1.8`](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md), and [OpenEBS Mayastor SPDK vs. LINSTOR/DRBD on Talos](./openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md)
