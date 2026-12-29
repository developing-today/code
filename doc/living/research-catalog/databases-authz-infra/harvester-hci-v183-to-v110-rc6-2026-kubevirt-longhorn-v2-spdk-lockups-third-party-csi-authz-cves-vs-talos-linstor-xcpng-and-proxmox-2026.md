# SUSE Harvester HCI v1.8.3–v1.10.0-rc6 (2026): KubeVirt + Longhorn v2 SPDK Lockups, Third-Party CSI Decoupling, AuthZ CVEs & Comparison vs. Talos/LINSTOR, XCP-ng & Proxmox

- **Slug:** `harvester-hci-v183-to-v110-rc6-2026-kubevirt-longhorn-v2-spdk-lockups-third-party-csi-authz-cves-vs-talos-linstor-xcpng-and-proxmox-2026`
- **Category:** `databases-authz-infra`
- **Lane:** `research-library-lane4`
- **Status:** `completed`
- **Last Researched:** `2026-12-29`
- **Next Refresh:** `2027-03-29`
- **Tracking:** `Refs #20785`
- **Related Catalog Articles:**
  - [KubeVirt v1.5–v1.10 Multi-Hypervisor HAL, TDX, CBT & Talos/LINSTOR Live Migration](./kubevirt-v15-to-v110-2025-2026-multi-hypervisor-hal-tdx-cbt-c-monitor-and-talos-linstor-live-migration-2026.md)
  - [Longhorn v1.8–v1.13 SPDK v2 Data Engine, Interrupt Mode & Talos Linux](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md)
  - [Cozystack 1.7–1.8 BlockStor, LINSTOR, Talm & Talos 1.14](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md)
  - [Talos 1.16-alpha & Omni 1.15.2 (Dec 2026)](./talos-116-alpha-and-omni-1152-dec-2026-ghsa-f8w3-image-pull-policy-uki-disk-guids-kvm-isolation-and-fips-revert-2026.md)
  - [XCP-ng 8.3 LTS & Xen Orchestra 6.0–6.12 vs. Talos/KubeVirt & IncusOS](./xcp-ng-83-lts-and-xen-orchestra-60-to-612-2025-2026-qcow2-ga-live-leaf-coalesce-xostor-linstor-k8s-csi-and-mcp-vs-talos-kubevirt-and-incusos-2026.md)
  - [Proxmox VE 9.0–9.3 & PDM 1.0 vs. XCP-ng 8.3 & Talos/KubeVirt](./proxmox-ve-90-to-93-and-proxmox-datacenter-manager-10-2025-2026-kernel-70-rust-pdm-lvm-volume-chains-linstor-drbd-and-arm64-vs-xcp-ng-83-and-talos-kubevirt-for-homelab-2026.md)
  - [IncusOS with LINSTOR vs. Talos Linux & XCP-ng for Threadripper Homelab](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md)
  - [LINSTOR 1.36.0 CBT Incremental DRBD Backups & DRBD Utils 9.36.2](./linstor-1360-cbt-incremental-drbd-backups-snapshot-cloning-h2-durability-and-drbd-utils-9362-2026.md)

## 1. Executive Summary

**SUSE Harvester** (commercialized as **SUSE Virtualization**, Apache-2.0) is an open-source, Kubernetes-native hyperconverged infrastructure (HCI) appliance that bundles **SUSE Linux Micro (SL Micro)**, **RKE2**, **KubeVirt**, **Longhorn**, **Kube-OVN**, **Containerized Data Importer (CDI)**, and an embedded **Rancher** UI into a single bare-metal ISO/PXE image.

Between late 2025 and December 2026 (`v1.7.0` through **`v1.9.1`** GA on Nov 9, 2026, **`v1.8.3`** security patch in Dec 2026, and **`v1.10.0-rc6`** in late Dec 2026), Harvester crossed three major architectural thresholds:

1. **Decoupling from mandatory Longhorn (`v1.10.0-rc`):** Installer support to skip the Longhorn default data disk (`#12129`, `#12085`), default `StorageClass` usage instead of hard-coded `harvester-longhorn` (`#12112`), and an initial third-party CSI VM backup/restore engine (`#10567`, `#12070`) make Harvester viable with external CSI or LINSTOR/DRBD storage rather than forcing Longhorn on every node.
2. **Unified VM + bare-metal container convergence (`v1.9.1` GA):** Bare-metal container workloads (`harvester-baremetal-container-workload`), node-local LVM CSI (`harvester-csi-driver-lvm`), VM Auto Balance (Descheduler), and `rancher-k3k` (replacing deprecated `rancher-vcluster`) allow running containers directly alongside KubeVirt VMs without nesting a full guest Kubernetes cluster.
3. **Hard-won operational and security lessons (late 2026):** `v1.9.1` and `v1.8.3` patched severe AuthZ and kernel flaws (**CVE-2026-99999** PwnEscape KVM guest-to-host escape, **CVE-2026-98432** IPv4 RCU UAF RCE, **CVE-2026-109910** read-only user VM lifecycle hijack, **CVE-2026-94289** cross-project VMImage exfiltration/decryption bypass, and **CVE-2026-123633/123007** `rke2-ingress-nginx` HTTP/2 RCEs), while flipping `shutdownVMOnMigrationFailure` to `false` after `v1.7.0`'s silent VM shutdown regression. Meanwhile, Longhorn v2's SPDK polling model triggered severe **kernel workqueue lockups** and replica-rebuild I/O pauses on Harvester nodes.

For `developing-today/code` (**Threadripper homelab**, **Fleet**, and **Super**), Harvester is a strong turnkey VMware ESXi replacement when Rancher multi-cluster governance is desired, **but** its heavy SL Micro + RKE2 + embedded Rancher footprint and Longhorn v2 SPDK friction make **Talos Linux 1.15/1.16 + KubeVirt/Cozystack + LINSTOR/DRBD** (or **XCP-ng 8.3 LTS / IncusOS + LINSTOR**) cleaner and leaner for our declarative bare-metal stack.

## 2. Architecture & Component Stack (2025–2026 Evolution)

Harvester turns each bare-metal host into an immutable-ish OS appliance (SL Micro with transactional/elemental-style image swaps) running an opinionated Kubernetes control plane and virtualization stack:

| Layer                   | `v1.7.1` (Feb 2026)        | `v1.8.3` (Dec 2026)        | `v1.9.1` GA (Nov 2026)                         | `v1.10.0-rc6` (Dec 2026, Pre-release)                  |
| ----------------------- | -------------------------- | -------------------------- | ---------------------------------------------- | ------------------------------------------------------ |
| **Base OS**             | SL Micro 6.1               | SL Micro 6.2               | SL Micro 6.2                                   | SL Micro 6.2 (SELinux labeling fixes `#12326`)         |
| **Kubernetes**          | RKE2 `v1.34`               | RKE2 `v1.35.10+rke2r1`     | RKE2 `v1.36`                                   | RKE2 `v1.36+` (Go `1.26`/`1.27` `#12046`)              |
| **Virtualization**      | KubeVirt `v1.6.3`          | KubeVirt `v1.7.4`          | KubeVirt `v1.8`                                | KubeVirt `v1.8+`                                       |
| **Storage Engine**      | Longhorn `v1.10.2`         | Longhorn `v1.11.3`         | Longhorn `v1.12` + LVM CSI GA                  | Optional Longhorn (`#12129`), 3P CSI Backup (`#10567`) |
| **SDN / Networking**    | Kube-OVN `v1.14.10`        | Kube-OVN `v1.15.4`         | Kube-OVN `v1.16`                               | Kube-OVN `v1.17.2` (`#12514`: BGP, VPC Egress, IPv6)   |
| **Image / Disk Import** | CDI `v1.62.0`              | CDI `v1.64.0`              | CDI `v1.65`                                    | CDI `v1.65+`                                           |
| **Management Plane**    | Embedded Rancher `v2.13.1` | Embedded Rancher `v2.14.3` | Embedded Rancher `v2.15` + `rancher-k3k` (Exp) | K8s Dashboard removed (`#12150`), Harvester MCP        |

### Key Architectural Shifts

- **Installer consolidation (`v1.9.0+`):** `harvester-installer` was merged into the main `harvester/harvester` repository, simplifying ISO/PXE/net-install builds for both **AMD64** and **ARM64** (`v1.5.0` introduced ARM64; full `amd64`/`arm64` ISOs and net-install artifacts ship on every `v1.8`/`v1.9`/`v1.10-rc` release).
- **Bare-metal containers & `rancher-k3k` (`v1.9.1`):** Historically, Harvester forced users to spin up RKE2 guest VMs to run containers. Enabling `harvester-baremetal-container-workload` in `v1.9.1` exposes the Harvester cluster directly as a downstream Kubernetes cluster in Rancher, while `rancher-k3k` deploys a nested K3s cluster to self-host Rancher without external control-plane hardware (replacing deprecated `rancher-vcluster`).
- **Storage decoupling (`v1.8.0` → `v1.10.0-rc6`):** `v1.8.0` added live storage migration between storage providers and reduced Longhorn resource reservations when using third-party CSI. `v1.9.1` graduated `harvester-csi-driver-lvm` (node-local LVM, no live migration) to GA. `v1.10.0-rc6` removes the hard-coded `harvester-longhorn` default (`#12112`), allows skipping the Longhorn default data disk at install time (`#12085`, `#12129`), and introduces an initial VM backup/restore engine for third-party CSI storage (`#10567`).
- **SDN maturity (`v1.6.0` → `v1.10.0-rc6`):** Kube-OVN progressed from experimental VXLAN in `v1.6.0` to L3 underlay connectivity and VPC topology UI (`v1.8.0`), overlay-attached guest clusters (`v1.9.0`), and BGP + VPC Egress gateways + IPv6 overlay/underlay (`v1.10.0-rc6`, `#10396`, `#10903`, `#11415`).

## 3. Security Advisories & Failure Modes (2026 Verified Evidence)

### Critical 2026 Security Patches (`v1.9.1` & `v1.8.3`)

- **CVE-2026-99999 (PwnEscape, `#11998`):** Missing IPv4 checksum offset validation in the SL Micro Linux kernel could allow a **KVM guest-to-host escape**. Patched in `v1.9.1` and backported to `v1.8.3` (`#12237`).
- **CVE-2026-98432 (`#12110`, `#12238`):** Linux kernel IPv4 options freed before an RCU grace period during TCP setup, creating a use-after-free RCE condition. Patched in `v1.9.1` and `v1.8.3`.
- **CVE-2026-109910 (`v1.9.1`):** Harvester's VM action API enforced **only read-level authorization**, allowing any user with a read-only project/namespace role to stop, migrate, reconfigure, or roll back any visible VM to an existing backup. Fixed to check action-specific write permissions.
- **CVE-2026-94289 (`v1.9.1`):** The VMImage validating webhook omitted source-image read authorization checks on clone requests, allowing a restricted project user to clone another project's VM image into their own namespace—and in the decrypt flow, **obtain it decrypted without holding the encryption key**.
- **CVE-2026-114406 / CVE-2026-111943 (`v1.9.1`):** Oct 2026 eMudhra intermediate CA private-key recovery compromise mitigated via updated `ca-certificates-mozilla` in SL Micro and rebuilding Harvester components with Go `1.26.10`.
- **CVE-2026-123633 / CVE-2026-123007 (`v1.8.3`, `#12450`):** Two unauthenticated NGINX HTTP/2 RCEs in `rke2-ingress-nginx`, mitigated by disabling HTTP/2 by default (`use-http2: "false"`).

### Operational Failure Modes & Caveats

1. **Longhorn v2 SPDK Kernel Workqueue Lockups (Verified KB, Jul 2026):** Longhorn v2's `spdk_tgt` busy-polls its pinned CPU mask (default `0x3`, CPUs `0` and `1`). When Linux host IRQ handlers or unbound kernel workqueues remain permitted on those same CPUs, nodes suffer kernel workqueue lockups that can terminate `rke2-server` and stall all Longhorn operations. Mitigation requires explicitly excluding SPDK CPUs from `/proc/irq/*/smp_affinity` and `/sys/devices/virtual/workqueue/*/cpumask` and persisting the masks across reboots.
2. **Longhorn v2 SPDK Stability Gaps (`v1.10.0-rc6`):** Active pre-release bugs include SPDK double-free crashes causing VM I/O errors and pauses during replica rebuild (`#12160`), VMs pausing under heavy-write replica rebuilds until `instance-manager` restarts (`#12327`), and stalled root disk expansion after CDI clone (`#12217`). Longhorn v2 also lacks GA backup parity in Harvester UI (`#11970`) and volume encryption is only landing in `v1.10` (`#7523`).
3. **In-Place OS-Swap TLS Corruption (`#10687`):** Clusters originally installed on `<=v1.4.1` with a separate data disk and upgraded continuously through `v1.7.x -> v1.8.0` suffered OS-swap corruption leaving two `p11-kit` files all-NUL in `/usr/share` on ~1/3 of nodes, breaking TLS for `containerd`, Longhorn, and `kubelet`.
4. **Silent Production VM Shutdown During Upgrades (`v1.7.0`–`v1.8.2`):** PR `#9326` in `v1.7.0` automatically powered off non-migratable VMs during node drain. `v1.8.3` and `v1.9.1` reversed this via `upgrade-config.shutdownVMOnMigrationFailure: false` (default), pausing the upgrade instead—though the toggle is CLI-only (`kubectl edit settings.harvesterhci.io upgrade-config`).
5. **Kube-OVN `v1.17.0` Regressions (`v1.10.0-rc`):** Pre-release testing surfaced untagged localnet VLAN frames (`#12438`), VPC NAT gateway SNAT drops after minutes (`#12440`), `InitOVSBridgeFailed` on NetworkManager-managed NICs (`#12564`), and `kubeovn-operator` CrashLoopBackOff from tight 500m/128Mi limits (`#12193`, bumped to Kube-OVN `v1.17.2` in `#12514`).
6. **Pre-GA LVM CSI Incompatibility (`v1.9.1`):** Upgrading to the GA `harvester-csi-driver-lvm` is breaking for pre-GA LVM volumes (must back up and delete beforehand), and node-local LVM disables live migration.

## 4. Performance & Benchmarks

- **Longhorn v1 vs. v2 (NVMe-oF & UBLK):** Longhorn v1 (Go/iSCSI userspace) is CPU- and latency-bound on fast NVMe arrays; Longhorn v2 (SPDK) substantially raises IOPS/throughput and adds a Linux **UBLK** frontend (`kernel >= 6.0`, `ublk_drv`, Longhorn `>= v1.9.0`, tunable `ublkNumberOfQueue` / `ublkQueueDepth`) that SUSE notes can outperform NVMe-oF on multi-core SSD hosts (vendor claim; workload-dependent). However, SPDK busy-polling burns dedicated cores continuously unless interrupt-mode maturity catches up (see [Longhorn v1.8–v1.13 SPDK analysis](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md)).
- **Control-Plane Overhead:** Running SL Micro + RKE2 + embedded Rancher + Longhorn + Kube-OVN consumes noticeably more baseline RAM and CPU per node than bare **Talos Linux + LINSTOR/DRBD** or **XCP-ng 8.3**—a key trade-off on 3-node homelab clusters where every core matters for Threadripper build/AI workloads.
- **LVM CSI Trade-off:** Node-local LVM (`v1.9.1` GA) eliminates network replication latency for scratch/stateless VMs or Raft-replicated databases (CockroachDB, Turso/NATS), at the cost of losing live migration and host-failure storage failover.

## 5. Comparison vs. Talos/LINSTOR, XCP-ng 8.3, Proxmox VE 9.x & IncusOS

| Dimension              | Harvester `v1.9.1` / `v1.10-rc6`                   | Talos 1.15/1.16 + KubeVirt + LINSTOR                | XCP-ng 8.3 LTS + XOSTOR         | Proxmox VE 9.x + PDM 1.0         | IncusOS + LINSTOR            |
| ---------------------- | -------------------------------------------------- | --------------------------------------------------- | ------------------------------- | -------------------------------- | ---------------------------- |
| **OS & Immutability**  | SL Micro 6.2 (mutable Escape Hatch / SSH possible) | Pure API-driven immutable OS (zero SSH, zero shell) | CentOS/Xen dom0 (mutable Linux) | Debian 13 / kernel 7.0 (mutable) | Immutable A/B image-based OS |
| **Hypervisor**         | KVM via KubeVirt `v1.8`                            | KVM via KubeVirt `v1.8`–`v1.10`                     | Xen 4.17 (Type-1)               | KVM/QEMU + LXC                   | KVM/QEMU + LXC               |
| **Default Storage**    | Longhorn v1/v2 (optional in `v1.10-rc`) + LVM CSI  | LINSTOR + DRBD 9 (kernel datapath, zero busy-poll)  | XOSTOR (LINSTOR/DRBD) / QCOW2   | ZFS / Ceph / LVM-thin / LINSTOR  | LINSTOR + ZFS                |
| **K8s Native?**        | Yes (RKE2 + embedded Rancher + `rancher-k3k`)      | Yes (pure upstream K8s, Cozystack option)           | No (external K8s CSI plugin)    | No (external K8s on VMs)         | No (OCI containers + VMs)    |
| **Multi-Tenant AuthZ** | Rancher RBAC + K8s RBAC (2026 AuthZ CVEs fixed)    | K8s RBAC + external AuthZ (SpiceDB/OpenFGA)         | XO 6 deny-by-default RBAC       | PVE ACLs + PDM 1.0               | OpenFGA integration          |
| **ARM64 Support**      | Full ISO/Net-install GA (`v1.5+`)                  | First-class ARM64                                   | Experimental / x86-first        | Unofficial / community ports     | First-class ARM64            |

## 6. Relevance to `developing-today/code` (Homelab, Fleet, Super & `id`)

1. **Threadripper Homelab Decision:** Do **not** adopt Harvester as the primary Threadripper homelab OS. Our existing direction (**Talos Linux + LINSTOR/DRBD** or **IncusOS/XCP-ng**) avoids Harvester's embedded Rancher/RKE2 overhead, SL Micro OS-swap upgrade hazards (`#10687`), and Longhorn v2 SPDK CPU-pinning lockups while giving kernel-speed DRBD 9 replication without burning dedicated polling cores.
2. **When Harvester Makes Sense (Fleet / Enterprise Edge):** If **Fleet** ever targets customer bare-metal environments already standardized on **SUSE Rancher Prime** (or exiting VMware ESXi with a GUI-first ops team), Harvester `v1.10+` with **Longhorn skipped** (`#12129`) + **LINSTOR/DRBD CSI** is a credible deployment target—provided `v1.9.1+` security baselines and `shutdownVMOnMigrationFailure: false` are enforced.
3. **AuthZ Design Lesson for `id` and `Super`:** **CVE-2026-109910** (action subresource checking only read RBAC) and **CVE-2026-94289** (clone/decrypt webhook skipping source-object read AuthZ) are textbook authorization anti-patterns. Any `id` or `Super` API that clones, forks, decrypts, or triggers lifecycle actions on cross-namespace resources must verify **both** destination write permission and source read/decrypt permission inside the mutating/validating path—never trusting caller-supplied source references.
4. **Cross-Platform / Wasm / Android:** Harvester is server/edge bare-metal (`amd64`/`arm64`) only; it has no Wasm or Android runtime role, though its `v1.9.1` **Harvester MCP server** (for Rancher Liz) signals a growing pattern of shipping read/ops MCP servers alongside infrastructure control planes (relevant to `pkgs/mcpx`).

## 7. Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts:** Component versions (`v1.8.3`, `v1.9.1`, `v1.10.0-rc6`), CVEs (`CVE-2026-99999`, `CVE-2026-98432`, `CVE-2026-109910`, `CVE-2026-94289`, `CVE-2026-114406`, `CVE-2026-111943`, `CVE-2026-123633`, `CVE-2026-123007`), `shutdownVMOnMigrationFailure` default flip, Longhorn v2 SPDK IRQ/workqueue lockup mechanics, and `v1.10.0-rc6` open/closed issues (`#12129`, `#12160`, `#12327`, `#12438`, `#12440`, `#10687`) are directly verified from Harvester's GitHub Releases, Release History wiki, and Harvester KB.
- **Vendor Claims:** SUSE's claim that Longhorn v2 UBLK outperforms NVMe-oF on high-spec SSD nodes and third-party vendor claims (e.g., Simplyblock) positioning Longhorn as fragile at scale require workload-specific fio/KubeVirt benchmarking before trusting in production.
- **Speculation / Forward-Looking:** Whether `v1.10.0` GA cleanly resolves all Longhorn v2 SPDK rebuild pauses (`#12160`, `#12327`) and Kube-OVN `v1.17.2` underlay regressions (`#12438`, `#12440`) remains unverified until `v1.10.0` GA ships and completes soak testing.

## 8. Primary Sources

- [Harvester GitHub Releases (`v1.8.3`, `v1.9.1`, `v1.10.0-rc6`)](https://github.com/harvester/harvester/releases)
- [Harvester Wiki — Release History (`v0.2.0`–`v1.9.1`)](https://github.com/harvester/harvester/wiki/Release-History)
- [Harvester Wiki — Base Operating System (`harvester-installer` merge in `v1.9.0`)](https://github.com/harvester/harvester/wiki/Base-Operating-System)
- [Harvester Knowledge Base — Longhorn V2 Data Engine Kernel Workqueue Lockup (Jul 27, 2026)](https://harvesterhci.io/kb/tags/longhorn/)
- [SUSE Blog — UBLK Frontend Support for SUSE Storage (Longhorn) v2 Data Engine (Dec 2025)](https://www.suse.com/blog/ublk-frontend-support-for-suse-storage-longhorn-v2-data-engine/)
