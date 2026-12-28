# Proxmox VE `9.0`–`9.3` & Proxmox Datacenter Manager `1.0` (2025–2026): Debian 13.8, Kernel `7.0`, Rust PDM, Thick-LVM Volume Chains, LINSTOR/DRBD & ARM64 vs. XCP-ng `8.3` LTS & Talos `1.15` / KubeVirt

- **Category**: Databases, AuthZ & Infra — Bare-Metal Hypervisors, Hyperconverged Storage & Homelab Infrastructure
- **Catalog Track**: Research Library Lane 4 — Databases, AuthZ & Infra (`Refs #20785`)
- **Last Verified**: 2026-12-27
- **Primary Subjects**: Proxmox VE `9.0`–`9.3` (Nov 25, 2026), Proxmox Datacenter Manager (`PDM 1.0`, Dec 4, 2025, Rust/Yew, GNU AGPLv3), LINSTOR/DRBD on Proxmox VE, Ceph Tentacle `20.2` vs. Umbrella `21.2`
- **Comparison Baselines**: XCP-ng `8.3` LTS / `9.0`-alpha + Xen Orchestra `6`, Talos Linux `1.15` Hypervisor + Sidero Omni `1.15` + KubeVirt, Rook-Ceph `1.21.5`, Longhorn `1.13`, Threadripper Homelab & `Fleet`

## Executive Summary

Between late 2025 and November 2026, **Proxmox Server Solutions** closed two of its biggest historical gaps against VMware VCF and XCP-ng/Xen Orchestra while retiring the Proxmox VE 8 generation (which reached **end of life in August 2026**):

1. **Proxmox VE `9.0` -> `9.3` (Nov 25, 2026)**: Built on **Debian 13.8 Trixie**, **QEMU 11.1**, **LXC 7.0**, **ZFS 2.4**, AppArmor `4.1`, and **Linux kernel `7.0`** (with `7.3` opt-in), `9.3` graduates **snapshots as volume chains on thick-provisioned LVM** and the **`nftables`-based `proxmox-firewall`** out of tech preview, adds a **cluster-wide multipath & SAN view** (iSCSI, Fibre Channel, NVMe-oF), introduces **GUI support for custom storage plugins** (directly streamlining third-party LINSTOR/DRBD workflows), adds **GUI HA maintenance mode**, **unique guest identities** across migrations/restores, automatic cluster CA renewal (`pvecm updatecerts` + `pvecm ca rotate`), and follows the August 5, 2026 **ARM64** release for NVIDIA Grace/Vera and UEFI ARMv9-A ([Proxmox VE 9.3 Forum Announcement](https://forum.proxmox.com/threads/proxmox-virtual-environment-9-3-released.187800/); [Mr.PlanB 9.3 Analysis](https://www.mrplanb.com/blog/proxmox-ve-9-3-release-whats-new); [NodeRings 9.2/9.3 Guide](https://noderings.com/blog/proxmox-ve-9-for-hosts)).
2. **Proxmox Datacenter Manager (`PDM 1.0`, Dec 4, 2025, GNU AGPLv3)**: Written in **Rust** with a **Rust/Yew** web UI and tested with **>5,000 remotes and >10,000 virtual guests**, PDM 1.0 delivers API-only multi-cluster/multi-site visibility, cross-datacenter remote live migration, multi-cluster EVPN SDN orchestration, OIDC/LDAP/AD auth, and unified Proxmox VE (`>= 8.4`) + Proxmox Backup Server (`>= 3.4`) oversight ([PDM 1.0 Press Release](https://www.proxmox.com/en/about/company-details/press-releases/proxmox-datacenter-manager-1-0); [PDM 1.0 Forum Announcement](https://forum.proxmox.com/threads/proxmox-datacenter-manager-1-0-stable.177320/)).
3. **Homelab & `Fleet` Decision**: Proxmox VE `9.3` is the strongest **general-purpose KVM/LXC toolkit** when you want zero subscription feature gates, native ZFS/Ceph/LINSTOR/NVMe-oF flexibility, and NVIDIA vGPU support; **XCP-ng `8.3` LTS + Xen Orchestra `6`** remains cleaner if you prefer an integrated Xen appliance with locked-down dom0; and **Talos Linux `1.15` (+ KubeVirt/LINSTOR)** remains the cleanest immutable, API-driven target when Kubernetes is the primary workload rather than mixed bare-metal VMs.

## 1. Release Cadence (`8.4` EOL -> `9.0` -> `9.3`) & Core Stack

| Release                      | Date                 | Kernel / Base                                                               | Verified Milestones & Operational Caveats                                                                                                                                                                                                                                                                                   |
| ---------------------------- | -------------------- | --------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Proxmox VE `8.4` EOL**     | Aug 2026             | Debian 12 Bookworm                                                          | No further security patches; must upgrade `8.4.1+` -> `9.x` via `pve8to9` (and Ceph Reef -> Squid _before_ leaving `8.4`) ([Proxmox 9.3 Forum](https://forum.proxmox.com/threads/proxmox-virtual-environment-9-3-released.187800/)).                                                                                        |
| **Proxmox VE `9.0` / `9.1`** | 2025–Early 2026      | Kernel `6.14` / `6.17`, Debian 13                                           | Introduced thick-LVM volume-chain snapshots and `nftables` firewall as tech previews ([NodeRings](https://noderings.com/blog/proxmox-ve-9-for-hosts)).                                                                                                                                                                      |
| **PDM `1.0` (Stable)**       | Dec 4, 2025          | Debian 13.2, Kernel `6.17`, Rust/Yew                                        | First stable multi-cluster manager (AGPLv3): remote live migration, EVPN across clusters, PVE + PBS remotes ([PDM 1.0 Forum](https://forum.proxmox.com/threads/proxmox-datacenter-manager-1-0-stable.177320/)).                                                                                                             |
| **Proxmox VE `9.2` + ARM64** | May 21 & Aug 5, 2026 | Kernel `7.0` default                                                        | Pre-selected Ceph Tentacle `20.2` for new installs; ARM64 landed Aug 5 for Grace/Vera & UEFI ARMv9-A (no Raspberry Pi/DT boards). **Caveat**: `9.2` ISO kernel `7.0.2-6-pve` hit `megaraid_sas`/JBOD NVMe issue (`CVE-2026-98432`, fixed in `7.0.14-15+`) ([NodeRings](https://noderings.com/blog/proxmox-ve-9-for-hosts)). |
| **Proxmox VE `9.3`**         | Nov 25, 2026         | Debian 13.8, Kernel `7.0` (`7.3` opt-in), QEMU `11.1`, LXC `7.0`, ZFS `2.4` | Thick-LVM volume-chain snapshots & `nftables` firewall GA (opt-in); cluster SAN/multipath view; custom storage plugin GUI; HA maintenance mode; unique guest IDs; auto cluster CA renewal; Ceph Umbrella `21.2.0` tech preview ([Mr.PlanB](https://www.mrplanb.com/blog/proxmox-ve-9-3-release-whats-new)).                 |

## 2. Storage Architecture: ZFS `2.4`, Thick-LVM Volume Chains, Ceph Tentacle vs. LINSTOR/DRBD

Proxmox VE `9.3` gives homelab and bare-metal operators four distinct storage tiers—each with sharp operational trade-offs:

1. **Thick-Provisioned LVM Volume-Chain Snapshots (GA in `9.3`)**:
   - Historically, shared SAN/iSCSI/FC/NVMe-oF thick LVM on Proxmox lacked native snapshots. `9.3` graduates **snapshots as volume chains** (`qcow2` over LVM) to production (opt-in via `Allow Snapshots as Volume-Chain`; affects new volumes and cannot be disabled while `qcow2` volumes exist) alongside a new cluster-wide **Datacenter -> SAN** multipath view ([Mr.PlanB](https://www.mrplanb.com/blog/proxmox-ve-9-3-release-whats-new)).
2. **Hyperconverged Ceph (Tentacle `20.2` Stable vs. Umbrella `21.2.0` Preview)**:
   - Fresh `pveceph` installs default to **Ceph Tentacle `20.2`**; existing `8.4` Reef clusters must follow the strict **Reef -> Squid (on `8.4`) -> PVE `9.3` -> Tentacle** path. Hold off on Ceph Umbrella `21.2.0` in production as it remains tech preview ([Proxmox 9.3 Forum](https://forum.proxmox.com/threads/proxmox-virtual-environment-9-3-released.187800/); [Mr.PlanB](https://www.mrplanb.com/blog/proxmox-ve-9-3-release-whats-new)).
3. **LINSTOR + DRBD on Proxmox VE (`9.3` Custom Storage Plugin GUI)**:
   - LINSTOR (controller + host satellites + in-kernel DRBD + Proxmox storage plugin) provides lower-latency, smaller-footprint replicated block storage than Ceph for 2–3 node Threadripper homelabs ([VirtualizationHowTo Nov 2026](https://www.virtualizationhowto.com/2026/11/your-proxmox-home-lab-has-another-free-storage-option-besides-ceph/)).
   - **Critical Quorum Footgun**: **LINSTOR/DRBD quorum is completely independent of Proxmox Corosync quorum**. On a 2-node + tiebreaker cluster, you must provision _both_ a Proxmox QDevice (for Corosync HA) _and_ a diskless DRBD tiebreaker (for storage split-brain prevention).
4. **Local ZFS `2.4` + Asynchronous Replication**:
   - Still the lowest-overhead option for single-node or small 2–3 node labs with NVMe mirrors when RPO of 1–15 minutes is acceptable and Proxmox Backup Server handles deduplicated off-host backups.

## 3. Proxmox Datacenter Manager (`PDM 1.0`): Multi-Cluster Rust Control Plane

PDM `1.0` directly answers Xen Orchestra's long-standing multi-pool advantage without introducing a proprietary appliance license ([PDM 1.0 Forum](https://forum.proxmox.com/threads/proxmox-datacenter-manager-1-0-stable.177320/); [PDM Roadmap](https://pve.proxmox.com/wiki/Proxmox_Datacenter_Manager_Roadmap)):

- **Architecture**: Standalone Debian 13 appliance written in **Rust** with a **Rust/Yew** frontend (GNU AGPLv3), managing arbitrary PVE (`>= 8.4`) and PBS (`>= 3.4`) remotes purely over API with Trust-On-First-Use (TOFU) onboarding and concurrent metric polling.
- **Scale & Capabilities**: Tested against **>5,000 remotes and >10,000 guests**; supports cross-datacenter remote guest migration (with conntrack persistence where host firewalls allow), centralized EVPN SDN zones/VNets across clusters, LDAP/AD/OIDC realms, custom filtered views, and centralized APT update/changelog visibility.
- **Maturity Caveat**: Deep per-cluster administration still links through to the target cluster's PVE/PBS web UI, and firewall management across remotes remains on the roadmap.

## 4. Comparative Matrix: Proxmox VE `9.3` vs. XCP-ng `8.3` LTS & Talos `1.15` / KubeVirt

| Dimension                          | Proxmox VE `9.3` + PDM `1.0`                                                          | XCP-ng `8.3` LTS / `9.0`-alpha + XO `6`                                                                                                | Talos Linux `1.15` + KubeVirt / Omni                                |
| ---------------------------------- | ------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| **Hypervisor / OS**                | KVM + LXC on Debian 13.8 (mutable Linux)                                              | Xen 4.17+ with locked-down dom0 appliance                                                                                              | Immutable, API-only Linux (no SSH/shell) + KubeVirt                 |
| **License & Feature Gating**       | GNU AGPLv3; **zero features gated** (subscription = enterprise repo + support)        | Open source; **XO appliance commercial tiers gate** LB, SDN controller, self-service, incremental replication unless built from source | MPL-2.0 Talos; Sidero Omni BSL/commercial for managed multi-cluster |
| **Storage Options**                | ZFS `2.4`, Ceph Tentacle, thick-LVM volume chains, NVMe-oF, LINSTOR/DRBD (GUI plugin) | Local ext/LVM/ZFS, NFS/iSCSI, XOSTOR (LINSTOR/DRBD whole-volume replication)                                                           | CSI-native: LINSTOR/DRBD, Rook-Ceph `1.21.5`, Longhorn `1.13` SPDK  |
| **Multi-Cluster Plane**            | Rust **PDM `1.0`** (AGPLv3, EVPN, remote live migration)                              | **Xen Orchestra `6`** (mature single-pane multi-pool + integrated backups)                                                             | **Sidero Omni `1.15`** / GitOps (Argo CD / Flux)                    |
| **GPU / vGPU & ARM64**             | **NVIDIA vGPU supported**; official ARM64 (Grace/Vera/UEFI ARMv9-A)                   | **No NVIDIA vGPU** ([CompareHypervisors](https://comparehypervisors.io/proxmox-vs-xcpng/))                                             | PCIe passthrough & K8s device plugins; strong ARM64                 |
| **Best Fit for Homelab & `Fleet`** | Mixed KVM/LXC/GPU homelab toolkit + zero license friction                             | Turnkey VM-centric appliance with integrated XO backups                                                                                | Pure Kubernetes-first `Fleet` clusters (immutable, GitOps)          |

Cross-references in this catalog:

- XCP-ng & Xen Orchestra: [XCP-ng 8.3 LTS & XOSTOR 2025–2026 Refresh](./xcp-ng-83-lts-and-xostor-2025-2026-refresh-xo-lite-4kn-largeblock-drbd-panic-caveats-and-talos-incusos-comparison-2026.md), [XCP-ng 8.3 LTS Live Leaf Coalesce & 9.0-Alpha](./xcp-ng-83-lts-aug-oct-2026-live-leaf-coalesce-linstor-db-backups-and-xcp-ng-90-alpha-dec-2026-2026.md), and [Xen Orchestra 6–6.10 RBAC & Hardening](./xen-orchestra-6-to-610-rbac-vmk-live-mount-and-vates-hardening-2026.md).
- Talos & Kubernetes Storage: [Talos Linux 1.15 Hypervisor & Sidero Omni 1.15](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md), [Rook-Ceph 1.20–1.21.5 on Talos](./rook-ceph-120-to-1215-msgr2-rbd-qos-automated-osd-replacement-and-talos-2026.md), and [Longhorn 1.8–1.13 SPDK v2 on Talos](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md).

## 5. Concrete Recommendations for Threadripper Homelab & `Fleet`

1. **Choose by Primary Control Plane, Not Just Hypervisor Benchmarks**:
   - If the Threadripper cluster is primarily a **Kubernetes `Fleet` substrate**, keep **Talos Linux `1.15`** bare-metal (avoiding double-hypervisor overhead and mutable Debian host drift).
   - If the cluster hosts **mixed general-purpose VMs, GPU/vGPU passthrough, Talos guest VMs, and LXC utilities**, **Proxmox VE `9.3` + PDM `1.0`** now beats XCP-ng `8.3` LTS on storage breadth (ZFS `2.4` + LINSTOR GUI plugin + thick-LVM volume chains), zero subscription feature gating, and NVIDIA vGPU support.
2. **Upgrading / Commissioning Checklist on `9.3`**:
   - Ensure kernel is updated past `7.0.14-15` (and rebooted) before trusting `megaraid_sas` or JBOD NVMe controllers; stick to **Ceph Tentacle `20.2`** (skip Umbrella `21.2.0` preview); and if running **LINSTOR/DRBD** on a 2-node lab, pair a Corosync QDevice with a diskless DRBD tiebreaker so both quorum domains stay aligned.

## Sources

- [Proxmox Forum — Proxmox Virtual Environment 9.3 Released (Nov 25, 2026)](https://forum.proxmox.com/threads/proxmox-virtual-environment-9-3-released.187800/)
- [Proxmox VE Wiki — Roadmap (Proxmox VE 9.3, Nov 25, 2026)](https://pve.proxmox.com/wiki/Roadmap)
- [Mr.PlanB — Proxmox VE 9.3 Release Notes: What Is New and What to Watch (Nov 26, 2026)](https://www.mrplanb.com/blog/proxmox-ve-9-3-release-whats-new)
- [NodeRings — Proxmox VE 9.3 and 9.2: Kernel 7.0, ARM64 & HA (Oct–Nov 2026)](https://noderings.com/blog/proxmox-ve-9-for-hosts)
- [Proxmox Press Release — Proxmox Datacenter Manager 1.0 Available (Dec 4, 2025)](https://www.proxmox.com/en/about/company-details/press-releases/proxmox-datacenter-manager-1-0)
- [Proxmox Forum — Proxmox Datacenter Manager 1.0 (Stable) (Dec 4, 2025)](https://forum.proxmox.com/threads/proxmox-datacenter-manager-1-0-stable.177320/)
- [Proxmox VE Wiki — Proxmox Datacenter Manager Roadmap](https://pve.proxmox.com/wiki/Proxmox_Datacenter_Manager_Roadmap)
- [CompareHypervisors — Proxmox VE vs. XCP-ng Product-for-Product Map (Nov 2026)](https://comparehypervisors.io/proxmox-vs-xcpng/)
- [VirtualizationHowTo — LINSTOR/DRBD on Proxmox Home Lab (Nov 17, 2026)](https://www.virtualizationhowto.com/2026/11/your-proxmox-home-lab-has-another-free-storage-option-besides-ceph/)
