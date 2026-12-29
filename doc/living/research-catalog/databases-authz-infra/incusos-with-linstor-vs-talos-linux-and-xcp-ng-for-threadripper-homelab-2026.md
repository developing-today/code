# IncusOS + LINSTOR vs. Talos Linux & XCP-ng for Threadripper Homelab

- **Revision**: `r2` (Deep Research Promotion)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`am-catalog-promotion-124951`, promoted from `lane4-b047`)
- **Date**: `2026-12-27`
- **Next Refresh**: `2027-03-01`
- **Tracking**: `Refs #20785`

## Executive Summary

Choosing the base operating system for a Threadripper homelab cluster comes down to **workload heterogeneity vs. pure Kubernetes minimalism**. **IncusOS** running **Incus `7.8`** (released December 18, 2026) combines an immutable, shell-less, API-only A/B hypervisor OS with native LXC, OCI, and KVM virtual machines, TPM-backed LUKS/ZFS encryption, native LINSTOR/Ceph/OVN, and `7.8`'s hardened PCI/SR-IOV IOMMU-group checks and per-direction OVN ACLs. **Talos Linux** remains the lowest-overhead choice for pure bare-metal Kubernetes (~100 MB footprint, <50 binaries, atomic `talosctl` A/B upgrades), while **XCP-ng** (with XOSTOR/LINSTOR) remains the practical home for legacy pre-`x86-64-v3` or non-TPM hardware. For a modern Threadripper homelab running mixed NixOS builder VMs, GPU/PCI passthrough, and nested Kubernetes clusters, **IncusOS + LINSTOR as the bare-metal hypervisor hosting Talos Linux Kubernetes VMs** captures the best of both worlds—provided you strictly back up TPM recovery keys before every BIOS update.

## Architecture & Platform Comparison (Late 2026)

| Dimension                 | IncusOS + Incus `7.8`                                                                                                   | Talos Linux (Bare Metal)                                             | XCP-ng (+ XOSTOR / LINSTOR)                                                        |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| **Workload Scope**        | Full hypervisor: KVM VMs, LXC system containers, OCI containers                                                         | Strictly Kubernetes pods (containerd)                                | Xen Type-1 hypervisor (VMs only; K8s via guest VMs)                                |
| **Immutability & Access** | Read-only signed A/B OS partitions; **no SSH, no shell**; API-only                                                      | Read-only immutable root FS; **no SSH, no shell**; gRPC (`talosctl`) | Mutable dom0 Linux with SSH & Xen Orchestra UI                                     |
| **Hardware Floor**        | **Strict**: `x86-64-v3` (Threadripper / Xeon E5 v3+), UEFI Secure Boot, **discrete TPM 2.0** (no software TPM fallback) | Broad x86-64 / ARM64; no mandatory discrete TPM 2.0                  | Broad legacy x86-64 (runs cleanly on older Xeon E5 v1/v2)                          |
| **Disk Encryption**       | Mandatory TPM-backed LUKS + ZFS full-disk encryption                                                                    | Optional ephemeral/state disk encryption (KMS/TPM/nodeID)            | Optional guest/SR encryption                                                       |
| **Storage Integration**   | Native local ZFS, LINSTOR/DRBD, Ceph, NVMe-oF TCP, iSCSI, clustered LVM                                                 | CSI drivers (LINSTOR/DRBD, Rook-Ceph, Longhorn, Mayastor) via K8s    | Xen SR + XOSTOR (LINSTOR/DRBD; docs note 7-node ceiling for standard XOSTOR pools) |
| **Networking**            | VLAN-aware bridges, OVS/OVN (per-direction ACLs in `7.8`), managed `routed` networks, native Tailscale & NetBird        | CNI (Cilium/Calico/Flannel) + KubeSpan (WireGuard)                   | Xen bridging / Open vSwitch / SDN controller                                       |
| **GPU / PCI Passthrough** | Reworked in Incus `7.8`: avoids needless driver unbind/rebind cycles & detects non-viable IOMMU groups                  | Supported via Talos system extensions for K8s GPU workloads          | Mature Xen PCI passthrough for VMs                                                 |

## Deep Dive: Incus `7.8` & IncusOS Operational Realities

### 1. What Changed in Incus `7.8` (December 18, 2026)

- **Verified fact (Security & Networking)**: Incus `7.8` enforces **per-direction OVN Network ACLs** (egress rules match traffic leaving a NIC, ingress rules match traffic arriving, so NIC-to-NIC traffic must pass both) and adds a **managed `routed` network type** that centralizes `ipv4.subnets`/`ipv6.subnets`, parent interface, VLAN, VRF, and host routing tables so instance IPs persist across restarts and migrations ([Incus 7.8 Release Announcement, Dec 18, 2026](https://discuss.linuxcontainers.org/t/incus-7-8-has-been-released/27763)).
- **Verified fact (PCI / SR-IOV & Storage Guardrails)**: Incus `7.8` reworks PCI and SR-IOV handling to skip unnecessary driver unbind/rebind cycles and detect devices that would form a **non-viable IOMMU group** before attaching them to a VM. It also caps temporary snapshot and live-migration overlays at **20% of disk size and 80% of free space** (aborting live migration and pausing the guest as a last resort rather than exhausting host storage) and caps concurrent backup/export compression to half of server CPUs ([Incus 7.8 Release Announcement](https://discuss.linuxcontainers.org/t/incus-7-8-has-been-released/27763)).
- **Verified fact (Observability & Cluster Upgrades)**: Incus `7.8` exposes native `incusos_*` host metrics over the same metrics certificate and caches internal/storage-pool metrics to cut Prometheus scrape overhead. However, **all cluster members must be `ONLINE` before upgrading**—starting an upgrade with an offline node blocks schema completion ([Incus 7.8 Release Announcement](https://discuss.linuxcontainers.org/t/incus-7-8-has-been-released/27763)).

### 2. IncusOS Hardware Floor & TPM Confidentiality Trade-Off

- **Verified fact**: Announced November 7, 2025, IncusOS requires **`x86-64-v3`** CPUs (Intel Xeon E5 v3+ or AMD Threadripper; older Xeon E5 v1/v2 cannot boot), UEFI Secure Boot, and a hardware **TPM 2.0** ([Stéphane Graber, Nov 7, 2025](https://stgraber.org/2025/11/07/introducing-incusos/); [IncusOS Official Docs](https://linuxcontainers.org/incus-os/docs/main/); [Stéphane Robert Hands-On, Jul 2026](https://www.stephane-robert.info/en/post/incus-os-cluster-without-a-shell/)).
- **Critical Failure Mode (BIOS Update PCR Drift)**: Because IncusOS defaults to confidentiality-first TPM-sealed LUKS/ZFS encryption, **any BIOS/UEFI firmware update that changes TPM PCR measurements invalidates automatic disk unlock** and forces manual entry of the disk recovery key at boot. In June 2026, a `systemd-cryptsetup` log-message format change caused IncusOS (`202606282332`) to misrecord TPM state in `/sys/firmware/efi/efivars/IncusOSTPMState-*` and refuse `incus admin os system security tpm-rebind`, leaving nodes requiring manual recovery-key entry on every reboot until fixed ([Linux Containers Forum #26898](https://discuss.linuxcontainers.org/t/incusos-tpm-rebind-blocked-after-bios-update-due-to-systemd-cryptsetup-log-message-change/26898)). Operational rule: **store every node's recovery key offline in a password manager / hardware vault before joining a cluster**, and pair with IP KVM / out-of-band console access for headless homelab reboots.

### 3. Talos Linux & XCP-ng Trade-Offs

- **Verified fact (Talos Linux)**: Talos Linux eliminates SSH, shells, and package managers with fewer than 50 binaries and a ~100 MB OS footprint, decoupling atomic OS upgrades (`talosctl upgrade`) from Kubernetes upgrades (`talosctl upgrade-k8s`) ([Qovery Talos Analysis, Nov 2026](https://www.qovery.com/blog/talos-linux-vs-standard-kubernetes-distributions-small-teams); [vCluster 2026 OS Guide](https://www.vcluster.com/blog/best-operating-systems-kubernetes-2026)).
- **Trade-off**: Talos excels when a machine runs **Kubernetes and nothing else**; if a Threadripper host also needs standalone NixOS builder VMs, Windows/Linux desktop GPU passthrough, or isolated LXC sandboxes, bare-metal Talos forces awkward KubeVirt layering compared to running Talos inside lean KVM VMs on IncusOS.
- **XCP-ng + XOSTOR**: Keeps older Xeon E5 v1/v2 or non-TPM hardware productive with Xen Orchestra management, though standard XOSTOR/LINSTOR documentation notes a 7-host support ceiling and mixing bare-metal Talos CSI with an external XCP-ng XOSTOR LINSTOR controller introduces cross-layer upgrade coupling ([XCP-ng Forum #10812](https://xcp-ng.org/forum/topic/10812/talos-k8s-cluster-with-xostor)).

## Fact vs. Claim vs. Speculation

- **Verified facts**: Incus `7.8` release date (Dec 18, 2026), per-direction OVN ACLs, managed `routed` networks, IOMMU-group checks, 20% disk / 80% free-space overlay limits, `incusos_*` metrics, and all-nodes-online upgrade constraint; IncusOS `x86-64-v3` + Secure Boot + TPM 2.0 floor and TPM PCR/recovery-key lock behavior; Talos Linux immutable API-only design ([Incus 7.8](https://discuss.linuxcontainers.org/t/incus-7-8-has-been-released/27763), [IncusOS Docs](https://linuxcontainers.org/incus-os/docs/main/), [Forum #26898](https://discuss.linuxcontainers.org/t/incusos-tpm-rebind-blocked-after-bios-update-due-to-systemd-cryptsetup-log-message-change/26898), [Qovery](https://www.qovery.com/blog/talos-linux-vs-standard-kubernetes-distributions-small-teams)).
- **Vendor / third-party claims**: Sidero Labs' blog reports Talos "wins" on idle memory/disk footprint and cites customer reports of 66% lower maintenance time ([Sidero Labs, Jul 2025](https://www.siderolabs.com/blog/which-kubernetes-is-the-smallest)), and third-party TCO models estimate ~200 MB OS RAM overhead and 40–60% lower ops cost vs. Ubuntu `kubeadm` ([OneUptime, Mar 2026](https://oneuptime.com/blog/post/2026-03-03-compare-talos-linux-tco-vs-other-kubernetes-distros/view)).
- **Speculation / forward design**: Running IncusOS + LINSTOR on Threadripper bare metal with dedicated Talos Linux KVM VMs for `Fleet` Kubernetes workloads will likely add `<3–5%` KVM virtualization overhead while unlocking instant NixOS builder VMs, GPU passthrough, and zero-drift host management—pending a local 3-node LINSTOR DRBD failover + IP-KVM recovery drill.

## Concrete Relevance to `developing-today/code`

- **`Fleet` & Threadripper Homelab**: Standardize modern Threadripper nodes (`x86-64-v3` + TPM 2.0 + IP KVM) on **IncusOS (`Incus 7.8`) + LINSTOR** as the unified hypervisor layer, running **Talos Linux VMs** for `Fleet` Kubernetes clusters (`Kubernetes 1.35`) alongside native KVM NixOS CI/remote-build VMs (leveraging `7.8` IOMMU-group checks for GPU/NVMe passthrough). Keep any legacy non-TPM / pre-`x86-64-v3` nodes on XCP-ng or Debian + Incus.
- **`id` & `Super`**: Use Incus `7.8`'s per-direction OVN ACLs and native Tailscale/NetBird support in IncusOS to isolate `id` staging replicas and `Super` build sandboxes on separate L2/L3 segments without manual host `nftables` drift.
- **`Launchpad` & Roc**: Provision ephemeral Linux/Android-emulator/Wasm test runners as fast LXC/KVM instances on IncusOS backed by LINSTOR thin snapshots, capped safely by `7.8`'s 20%/80% overlay guardrails.

## Related Research

- Primary deep dive: [Incus (`7.8`, Dec 2026) & IncusOS (2025–2026)](./incus-78-and-incusos-2025-2026-immutable-hypervisor-linstor-driver-ovn-acls-and-routed-networks-2026.md)
- Talos & LINSTOR companions: [OpenEBS Mayastor SPDK vs. LINSTOR/DRBD on Talos](./openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md) and [Kubernetes `1.35` (Timbernetes)](./kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md)

## Primary Sources

- [Linux Containers Forum — Incus `7.8` Release Announcement (Dec 18, 2026)](https://discuss.linuxcontainers.org/t/incus-7-8-has-been-released/27763)
- [Linux Containers — IncusOS Official Documentation](https://linuxcontainers.org/incus-os/docs/main/)
- [Stéphane Graber — Introducing IncusOS! (Nov 7, 2025)](https://stgraber.org/2025/11/07/introducing-incusos/)
- [Linux Containers Forum `#26898` — IncusOS TPM Rebind & BIOS PCR Recovery Trade-Off (Jun–Nov 2026)](https://discuss.linuxcontainers.org/t/incusos-tpm-rebind-blocked-after-bios-update-due-to-systemd-cryptsetup-log-message-change/26898)
- [Stéphane Robert — Incus OS: 3-Node Shell-less Cluster Hands-On (Jul 1, 2026)](https://www.stephane-robert.info/en/post/incus-os-cluster-without-a-shell/)
- [Qovery — Talos Linux vs. Standard Kubernetes Distributions (Nov 6, 2026)](https://www.qovery.com/blog/talos-linux-vs-standard-kubernetes-distributions-small-teams)
- [Sidero Labs — Which Kubernetes Is the Smallest? (Jul 8, 2025)](https://www.siderolabs.com/blog/which-kubernetes-is-the-smallest)
- [XCP-ng Forum `#10812` — Talos K8s Cluster with XOSTOR/LINSTOR](https://xcp-ng.org/forum/topic/10812/talos-k8s-cluster-with-xostor)
