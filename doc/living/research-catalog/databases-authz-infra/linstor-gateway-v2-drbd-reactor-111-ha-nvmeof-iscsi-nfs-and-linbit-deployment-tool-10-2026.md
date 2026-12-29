# LINSTOR Gateway `v2.0+`, DRBD Reactor (`v1.11`), and LINBIT Deployment Tool `1.0`: HA NVMe-oF/iSCSI/NFS Failover vs. Talos/Piraeus and XCP-ng (2026)

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`lane4-b081`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: Threadripper Homelab, `Fleet`, XCP-ng / Proxmox external HA storage gateways, and Talos Linux + Piraeus/LINSTOR architectural boundary
- **Related catalog notes**:
  - [LINSTOR `1.35.2`, DRBD `9.3.4`, Piraeus `2.11`: Consistency Groups, QoS, and RWX (2026)](./linstor-1352-drbd-934-piraeus-211-consistency-groups-qos-and-rwx-2026.md)
  - [DRBD `9.3.5`, LINSTOR Quorum Split-Brain, and NVMe/TCP Benchmarks (2026)](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md)
  - [DRBD 9 Mainline Linux `7.5` `for-next` (Dec 2026) and Talos LINSTOR kmod Elimination](./drbd-9-mainline-linux-75-for-next-dec-2026-and-talos-linstor-kmod-elimination-2026.md)
  - [Cozystack `v1.7`–`v1.8`, `Blockstor` (Go LINSTOR-Compatible Storage), `talm` Talos `v1.14` DRBD/ZFS Gotchas, and CNCF Incubation Review (2026)](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md)
  - [Piraeus LINSTOR `2.12`, DRBD `9.3.4`, and XCP-ng `8.3` XOSTOR Late-2026 Refresh](./piraeus-linstor-212-drbd-934-and-xcp-ng-83-xostor-late-2026-refresh.md)

## Executive Summary

While our existing Lane 4 notes cover **LINSTOR/Piraeus CSI inside Kubernetes** and **XOSTOR inside XCP-ng**, LINBIT's 2026 bare-metal HA storage-gateway stack combines three distinct components that expose DRBD-replicated volumes over standard network storage protocols (**NVMe-oF/TCP or RDMA, iSCSI, and NFS**) without requiring Pacemaker/Corosync ([LINBIT HA/DR/SDS Overview, Aug 31, 2026](https://linbit.com/blog/meeting-your-ha-dr-sds-goals-with-linbit-software/)):

1. **LINSTOR Gateway `v2.0+` (Feb 2026)**: Open-source control plane (`LINBIT/linstor-gateway`) provisioning HA iSCSI targets, NFS exports, and NVMe-oF targets on top of LINSTOR + DRBD Reactor. **`v2.0.0` changed the REST API port from `8080` to `8337`** (Feb 16, 2026) and ships a built-in `linstor-gateway check-health` preflight command ([iSCSI Guide](https://linbit.com/blog/create-a-highly-available-iscsi-target-using-linstor-gateway/); [NFS for Proxmox Guide](https://linbit.com/blog/highly-available-nfs-for-proxmox-with-linstor-gateway/); [`LINBIT/linstor-gateway`](https://github.com/LINBIT/linstor-gateway)).
2. **DRBD Reactor (`v1.11.0-rc.1`, Feb 2026) & Promoter Plugin**: Lightweight Cluster Resource Manager (CRM) that replaces Pacemaker/Corosync for 3+ node DRBD HA clusters by using **DRBD's own quorum and `may promote` state** directly, generating `systemd` unit overrides (`drbd-promote@.service`, `drbd-resources@.target`, and `ocf.ra@` shims) and exposing Prometheus metrics ([DRBD Reactor & Promoter](https://linbit.com/blog/drbd-reactor-promoter/); [LINBIT Release Announcements](https://forums.linbit.com/c/release-announcements/9?page=1)).
3. **LINBIT Deployment Tool `1.0` -> `1.0.2` (Jun 15–22, 2026)**: Workstation-side desktop GUI (Linux, Windows, macOS) bundling its own Python/`ansible-core` runtime to drive upstream `linbit.*` Ansible collections over SSH across AlmaLinux/EL (including stripped EL10 cloud images), Ubuntu, and Debian — orchestrating DRBD, LINSTOR, HA controller DB, DRBD Reactor, HA gateways, clean rollback/reset, and **optional LINSTOR master passphrase encryption** (`1.0.2`) for S3 backup keys, LUKS volume keys, and SED drive passwords ([Release `1.0`](https://forums.linbit.com/t/linbit-deployment-tool-1-0-release/1228); [Release `1.0.2`](https://forums.linbit.com/t/linbit-deployment-tool-release-1-0-2/1231)).

## 1. Architecture: Quorum-Driven `systemd` Failover vs. Pacemaker

- **Zero Separate Cluster Messaging Layer**: Traditional Pacemaker + Corosync stacks duplicate quorum and membership messaging alongside DRBD. DRBD Reactor listens directly to DRBD's kernel state (`quorum` + `may promote`) on 3+ node clusters (including mixed diskful/diskless/arbiter topologies). Before promoting, nodes apply a state-weighted backoff sleep so a node with healthy local disks wins the promotion race ([DRBD Reactor & Promoter](https://linbit.com/blog/drbd-reactor-promoter/)).
- **`systemd`-Native Service Lifecycle**: For each HA resource (an iSCSI target, NFS export, NVMe-oF subsystem, or even the **HA LINSTOR controller itself**), the Promoter plugin writes runtime overrides under `/var/run/systemd/system/` grouping services into `drbd-resources@<name>.target`, using `systemd`'s `OnFailure` handling and `ocf.ra@` shims for OCF agents.
- **Data Path Separation**: Client access runs over **NVMe/TCP** (default; RDMA/RoCE supported at the kernel level), iSCSI, or NFS via a floating service VIP, while inter-node block replication runs independently over DRBD's TCP/RDMA protocol using a **quick-sync bitmap** for fast post-failure resynchronization ([Aug 2026 LINBIT Overview](https://linbit.com/blog/meeting-your-ha-dr-sds-goals-with-linbit-software/)).
- **Licensing Boundary**: DRBD (GPL), LINSTOR, DRBD Reactor, and LINSTOR Gateway are open source; **DRBD Proxy** (WAN async buffering) is commercial per-node licensed, and LINBIT Deployment Tool requires a free evaluation/support registration to pull certified LINBIT packages ([Aug 2026 Overview](https://linbit.com/blog/meeting-your-ha-dr-sds-goals-with-linbit-software/); [Deployment Tool `1.0`](https://forums.linbit.com/t/linbit-deployment-tool-1-0-release/1228)).

## 2. Comparison: LINSTOR Gateway + DRBD Reactor vs. Piraeus/Talos CSI vs. XOSTOR

| Dimension                     | LINSTOR Gateway `v2.0+` + DRBD Reactor                                               | Piraeus Operator (`2.12`) on Talos Linux                                     | XCP-ng `8.3` XOSTOR                             |
| ----------------------------- | ------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------- | ----------------------------------------------- |
| **Target OS / Control Plane** | Traditional `systemd` Linux (EL/AlmaLinux, Ubuntu, Debian, Proxmox VE)               | Immutable Kubernetes OS (**Talos Linux** — no `systemd`, no SSH, no Ansible) | Xen hypervisor (`XAPI` integrated LINSTOR/DRBD) |
| **Exposed Protocols**         | **HA NVMe-oF (TCP/RDMA), iSCSI, NFS** (+ HA LINSTOR controller)                      | Kubernetes CSI (RWO block, RWX via NFS/CSI)                                  | XCP-ng Storage Repository (SR) for Xen VMs      |
| **HA Orchestration**          | **DRBD Reactor** (`systemd` overrides + DRBD quorum; no Corosync)                    | Kubernetes scheduler + Piraeus HA Controller                                 | XAPI + LINSTOR/DRBD quorum                      |
| **Deployment Automation**     | **LINBIT Deployment Tool `1.0.2`** (SSH + bundled `ansible-core`) or manual packages | GitOps / Helm / `talm` / Sidero Omni                                         | `xo-cli` / Xen Orchestra                        |

## 3. Verified Failure Modes & Operational Guardrails

1. **Incompatible with Immutable `systemd`-less OSes (Talos Linux)**: Because DRBD Reactor dynamically writes `systemd` unit overrides and LINBIT Deployment Tool relies on SSH + Ansible + DKMS/distro packages, **neither runs natively on Talos Linux**. On Talos, use Piraeus Operator / CSI (or evaluate Cozystack's Go `Blockstor`). Use LINSTOR Gateway + DRBD Reactor only on dedicated Debian/Ubuntu/EL storage appliances or Proxmox hosts.
2. **Host Service Collision (NFS/iSCSI)**: Installing `nfs-kernel-server` automatically enables `nfs-server.service`; failing to run `systemctl disable --now nfs-server.service` causes host systemd units to fight DRBD Reactor for exclusive ownership of exports ([NFS Guide](https://linbit.com/blog/highly-available-nfs-for-proxmox-with-linstor-gateway/)).
3. **Port `8080` -> `8337` Breaking Change (`v2.0.0`)**: Upgrades or scripts targeting LINSTOR Gateway's old REST port `8080` fail silently or hit port collisions unless updated to **`8337`** ([iSCSI Guide](https://linbit.com/blog/create-a-highly-available-iscsi-target-using-linstor-gateway/)).
4. **Demotion Failure & Former-Primary Emergency Mode**: If quorum is lost and DRBD demotion fails (e.g., stuck open file handles), DRBD Reactor executes configured fencing (`poweroff`/`reboot`); operators must verify fencing targets and clean shutdown ordering so returning nodes don't stall in emergency mode ([DRBD Reactor & Promoter](https://linbit.com/blog/drbd-reactor-promoter/)).
5. **Master Passphrase Recovery Discipline (`1.0.2`)**: LINBIT Deployment Tool `1.0.2` intentionally never writes the LINSTOR master passphrase (protecting S3 backup keys, LUKS, and SED passwords) to disk or cluster metadata — losing the downloaded recovery sheet permanently locks encrypted backups/volumes ([Release `1.0.2`](https://forums.linbit.com/t/linbit-deployment-tool-release-1-0-2/1231)).

## 4. Fact vs. Vendor Claim vs. Speculation

- **Verified facts**: LINSTOR Gateway `v2.0.0` changed its REST API port from `8080` to `8337` (Feb 16, 2026); `drbd-reactor v1.11.0-rc.1` (Feb 17, 2026) uses DRBD quorum + `systemd` overrides (`drbd-promote@.service`, `drbd-resources@.target`, `ocf.ra@`) and Prometheus metrics; LINBIT Deployment Tool `1.0` (Jun 15, 2026) and `1.0.2` (Jun 22, 2026) bundle Python/`ansible-core`, target EL/Ubuntu/Debian over SSH, and added optional LINSTOR master passphrase setup; DRBD Proxy is closed-source per-node licensed while DRBD/LINSTOR/DRBD Reactor/LINSTOR Gateway are open source.
- **Vendor claims**: Low throughput/latency impact from kernel-level DRBD and "almost trivial" HA target provisioning via LINSTOR Gateway / Deployment Tool without manual residue on rollback.
- **Speculation / open questions**: Whether LINBIT will expose a containerized/Kubernetes-native LINSTOR Gateway operator suitable for Talos Linux clusters, and how NVMe/TCP failover latency under DRBD Reactor compares against Mayastor SPDK or Ceph RBD in a 3-node Threadripper homelab.

## 5. Concrete Relevance to Threadripper Homelab & `Fleet`

1. **Clear OS Split for Homelab Storage**: If our Threadripper cluster runs **Talos Linux**, keep storage inside **Piraeus Operator / LINSTOR CSI** (or track Cozystack `Blockstor`) — do **not** try to shoehorn DRBD Reactor or LINBIT Deployment Tool onto Talos. If we ever deploy a dedicated 3-node **Debian/AlmaLinux SAN or Proxmox/XCP-ng external storage tier**, LINSTOR Gateway `v2.0+` (port `8337`) + DRBD Reactor is a dramatically simpler HA NVMe-oF/NFS/iSCSI alternative to Pacemaker/Corosync.
2. **Tiered Resource Groups for Mixed Media**: Follow LINBIT's `--resource-group` pattern when exposing NFS (for ISOs, backups, and Nix cache staging) on high-capacity spinning disks while keeping low-latency NVMe pools dedicated to block/DB workloads.
3. **Passphrase & Prometheus Hygiene**: Scrape DRBD Reactor's built-in Prometheus endpoint alongside LINSTOR controller metrics, and store any LINSTOR master passphrase recovery sheet in OpenBao/offline encrypted vault if enabling `1.0.2` backup/LUKS encryption.

## References

1. [LINBIT Blog — _Meeting Your HA, DR, & SDS Goals with LINBIT Software_ (Aug 31, 2026)](https://linbit.com/blog/meeting-your-ha-dr-sds-goals-with-linbit-software/)
2. [LINBIT Blog — _Create a Highly Available iSCSI Target Using a LINSTOR Gateway Cluster_ (`v2.0.0` port `8337` changelog, Feb 16, 2026)](https://linbit.com/blog/create-a-highly-available-iscsi-target-using-linstor-gateway/)
3. [LINBIT Blog — _Highly Available NFS for Proxmox With LINSTOR Gateway_ (`nfs-server.service` disable & `--resource-group`, Feb 16, 2026)](https://linbit.com/blog/highly-available-nfs-for-proxmox-with-linstor-gateway/)
4. [GitHub — `LINBIT/linstor-gateway` (`check-health`, HA iSCSI/NFS/NVMe-oF)](https://github.com/LINBIT/linstor-gateway)
5. [LINBIT Blog — _High Availability with DRBD Reactor & Promoter_ (`systemd` overrides, DRBD quorum, `ocf.ra@`, HA LINSTOR controller)](https://linbit.com/blog/drbd-reactor-promoter/)
6. [LINBIT Community — _Release Announcements_ (`drbd-reactor v1.11.0-rc.1`, `linstor-proxmox v8.2.0-rc.1`, `WinDRBD 1.2.7`, Feb 2026)](https://forums.linbit.com/c/release-announcements/9?page=1)
7. [LINBIT Community — _LINBIT Deployment Tool 1.0 release_ (Jun 15, 2026)](https://forums.linbit.com/t/linbit-deployment-tool-1-0-release/1228)
8. [LINBIT Community — _LINBIT Deployment Tool — Release 1.0.2_ (Backup encryption master passphrase, Jun 23, 2026)](https://forums.linbit.com/t/linbit-deployment-tool-release-1-0-2/1231)
