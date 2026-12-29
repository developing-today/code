# Cozystack `v1.7`–`v1.8`, `Blockstor` (Go LINSTOR-Compatible Storage), `talm` Talos `v1.14` DRBD/ZFS Gotchas, and CNCF Incubation Review (2026)

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`lane4-b079`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: Threadripper Homelab, `Fleet`, `Super`, Talos Linux + LINSTOR/DRBD + KubeVirt / XCP-ng evaluation
- **Naming clarification**: In Lane 4's scope (_"Comfy stack (verify exact project naming/variants)"_), the Talos Linux + Kubernetes + LINSTOR/DRBD + KubeVirt bare-metal private-cloud platform is **[Cozystack](https://cozystack.io/topics/platform/)** (`cozystack.io`, CNCF Sandbox -> Incubation General Technical Review `cncf/toc#2305`), distinct from the ComfyUI/ComfyOrg generative-AI node graph stack.
- **Related catalog notes**:
  - [Cozystack `v1.6.0` Talos, KubeVirt, and LINSTOR Bare-Metal Private Cloud Evaluation (Starter)](./starter-cozystack-v160-talos-kubevirt-linstor-bare-metal-private-cloud-evaluation-2026.md)
  - [LINSTOR `1.35.2`, DRBD `9.3.4`, Piraeus `2.11`: Consistency Groups, QoS, and RWX (2026)](./linstor-1352-drbd-934-piraeus-211-consistency-groups-qos-and-rwx-2026.md)
  - [Piraeus LINSTOR `2.12`, DRBD `9.3.4`, and XCP-ng `8.3` XOSTOR Late-2026 Refresh](./piraeus-linstor-212-drbd-934-and-xcp-ng-83-xostor-late-2026-refresh.md)
  - [Talos Linux `1.15` Hypervisor, TPM Lock, and Sidero Omni `1.15` (2026)](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
  - [XCP-ng `8.3` LTS vs. Talos KubeVirt and IncusOS LINSTOR for Threadripper Homelab (Starter)](./starter-xcp-ng-83-lts-vs-talos-kubevirt-and-incusos-linstor-for-threadripper-homelab-2026.md)
  - [KubeVirt VM Live Migration with LINSTOR/DRBD and Kube-OVN on Talos (Starter)](./starter-kubevirt-vm-live-migration-with-linstor-drbd-and-kube-ovn-on-talos-2026.md)

## Executive Summary

Between September and December 2026, **Cozystack** evolved from an x86-only Talos + LINSTOR + KubeVirt PaaS into a multi-architecture CNCF Incubation candidate with four major developments directly relevant to our Threadripper homelab and `Fleet` infrastructure:

1. **Cozystack `v1.7.0` (Oct 29, 2026) & `v1.8.0` (Late 2026)**:
   - **`v1.7.0`**: Added **`arm64` builds** (demonstrated on three 8 GB Raspberry Pi 5 boards running Cloud Hypervisor + GICv2, HA etcd, and replicated storage), **Proxmox VE as an alternative tenant Kubernetes substrate alongside KubeVirt**, automated VMware imports, extensible Marketplace, per-tenant observability (`VictoriaMetrics`, `VictoriaLogs`, `Grafana`, `Alerta`, optional OTel tracing), and backups for all major managed databases ([Cozystack Blog](https://cozystack.io/blog/)).
   - **`v1.8.0`**: Gave every tenant Kubernetes cluster its own `etcd`, introduced the **`cozyplane` VPC network**, issued PostgreSQL passwords without storing them in cleartext secrets, brought logs/metrics into the console, and signed every release artifact and container image ([Cozystack Platform](https://cozystack.io/topics/platform/)).
2. **`Blockstor` — Go LINSTOR-Compatible Storage System**: The Cozystack team open-sourced **[`Blockstor`](https://cozystack.io/topics/storage/)**, written from scratch in Go with **LVM and ZFS backends, DRBD replication, and a LINSTOR-compatible REST API** so existing LINSTOR/Piraeus client tooling works unchanged without requiring LINBIT's Java-based LINSTOR controller.
3. **CNCF Incubation General Technical Review & AI Conformance**: Cozystack completed its CNCF General Technical Review (`cncf/toc#2305`, living `GENERAL_TECHNICAL_REVIEW.md` with measured overhead, load, and upgrade gaps; Sep 29, 2026) and passed **CNCF Kubernetes AI Conformance** (`v1.35` self-assessment accepted; [Cozystack Blog](https://cozystack.io/blog/); [Platform](https://cozystack.io/topics/platform/)).
4. **Hard-Won Talos `v1.14` + DRBD/ZFS Operational Guardrails (`cozystack/talm`, Oct 20, 2026)**:
   - **Explicit `drbd_transport_tcp` module load (`#252`)**: On Talos `v1.14`, DRBD stays **Diskless** unless `drbd_transport_tcp` is loaded explicitly ([`cozystack/talm` Releases](https://github.com/cozystack/talm/releases)).
   - **Disable ZFS pool export on shutdown (`#251`)**: Exporting ZFS pools on shutdown **hangs LINSTOR-on-ZFS nodes in `rebooting`**; `talm` now skips ZFS pool export by default (`zfs.exportOnShutdown: true` opts back in).
   - **Stretched-cluster DRBD quorum timeouts**: Default LAN timeouts cause Piraeus HA fencing and rebalance storms over WAN/multi-DC links; Cozystack prescribes `linstor controller drbd-options --connect-int 15 --ping-int 15 --ping-timeout 20 --drbd-timeout 120` ([DRBD Stretched Tuning Docs](https://cozystack.io/docs/operations/stretched/drbd-tuning/)).

## 1. Cozystack `v1.8` + `Blockstor` vs. Raw Talos + Piraeus LINSTOR vs. XCP-ng `8.3` LTS

| Dimension                         | Cozystack `v1.7`–`v1.8` (+ `Blockstor`)                                                                                                                                      | Raw Talos + Piraeus LINSTOR                                                   | XCP-ng `8.3` LTS / `9.0` Alpha (Dec 18, 2026)                                                                                                                                                                                                     |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Control Plane & Multi-Tenancy** | Full Kubernetes-native private cloud (tenant clusters with per-tenant `etcd`, `cozyplane` VPCs, KubeVirt or Proxmox substrate, managed Postgres/ClickHouse/VictoriaMetrics). | DIY assembly of Talos, Cilium/Kube-OVN, Piraeus, KubeVirt, and CloudNativePG. | Traditional Xen hypervisor (`8.3` LTS supported until **2028-11-30**; `9.0 Alpha` shipped Dec 18, 2026; [XCP-ng Releases](https://docs.xcp-ng.org/releases/)) with XOSTOR (LINSTOR) requiring synchronized LINSTOR versions across pool upgrades. |
| **Storage Control Plane**         | Piraeus/LINSTOR (Java) **or** new Go-based **`Blockstor`** (LINSTOR-compatible REST API + LVM/ZFS + DRBD).                                                                   | LINBIT/Piraeus LINSTOR (Java controller + Go/C satellites + DRBD).            | XOSTOR (LINSTOR + DRBD integrated into XAPI).                                                                                                                                                                                                     |
| **Hardware Footprint**            | Scales from 3× 8 GB Raspberry Pi 5 (`arm64`, Cloud Hypervisor) up to bare-metal Threadripper racks.                                                                          | Flexible bare-metal / homelab footprint.                                      | Dedicated x86_64 Xen hosts; strong VM isolation, lighter K8s-native GitOps story.                                                                                                                                                                 |

## 2. Concrete Relevance to Threadripper Homelab & `Fleet`

1. **Apply `talm`'s two Talos `v1.14+` DRBD/ZFS fixes immediately** even if we run raw Talos instead of full Cozystack: always load `drbd_transport_tcp` explicitly and disable ZFS pool export on shutdown for LINSTOR-on-ZFS nodes to prevent reboot hangs.
2. **Track `Blockstor` as a lightweight Go alternative to Java LINSTOR**: If `Blockstor`'s LINSTOR-compatible REST API matures cleanly across ZFS + DRBD on Talos, it eliminates JVM memory overhead on compact homelab/edge nodes while keeping existing `linstor` CLI & CSI workflows intact.
3. **Use Cozystack's stretched-cluster DRBD timeout formula** (`--connect-int 15 --ping-int 15 --ping-timeout 20 --drbd-timeout 120`) whenever testing cross-site or tailnet/WireGuard-linked DRBD storage replicas to prevent spurious Piraeus HA fencing storms.

## References

1. [Cozystack Storage — _`Blockstor`: A LINSTOR-Compatible Storage System for Kubernetes Written in Go_ & Cozystack `v1.6`/`v0.40`](https://cozystack.io/topics/storage/)
2. [Cozystack Platform — _Cozystack `v1.8.0` (`cozyplane` VPCs, Per-Tenant `etcd`, Signed Releases, CNCF AI Conformance)_](https://cozystack.io/topics/platform/)
3. [Cozystack Blog — _Cozystack `v1.7` (`arm64`, Proxmox Substrate, VictoriaMetrics/Logs)_, _3× Raspberry Pi 5 Cloud_, & _CNCF General Technical Review (`cncf/toc#2305`)_ (Sep–Nov 2026)](https://cozystack.io/blog/)
4. [`cozystack/talm` Releases — Talos `v1.14` Typed Configs, `drbd_transport_tcp` (`#252`), ZFS Shutdown Hang Fix (`#251`), Secret-Masking Dry-Run (Oct 20, 2026)](https://github.com/cozystack/talm/releases)
5. [Cozystack Docs — _LINSTOR DRBD Stretched-Cluster Quorum & Timeout Tuning_](https://cozystack.io/docs/operations/stretched/drbd-tuning/)
6. [XCP-ng Documentation — _Release History (`8.3` LTS to `2028-11-30`, `9.0 Alpha` Dec 18, 2026)_](https://docs.xcp-ng.org/releases/)
