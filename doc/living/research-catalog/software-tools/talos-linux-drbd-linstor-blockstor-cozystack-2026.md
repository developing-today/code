---
slug: talos-linux-drbd-linstor-blockstor-cozystack-2026
title: "Talos Linux 1.13, DRBD 9.3.1 (kTLS Pitfall), LINSTOR/Piraeus & Cozystack Blockstor (2026)"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - talos-linstor-blockstor-homelab-k8s-storage.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# `Talos Linux 1.13`, `DRBD 9.3.1` (`kTLS` Pitfall), `LINSTOR`/`Piraeus` & `Cozystack` `Blockstor` (2026)

## Summary

The **Talos Linux + DRBD + LINSTOR (Piraeus Operator v2)** stack is the premier immutable bare-metal Kubernetes + KubeVirt storage foundation in 2026—and also saw two major developments: a **severe `DRBD 9.3.1` + `kTLS` kernel bad-page cascade** reported on **Talos `1.13.0`** (May 2026, `LINBIT/drbd#134`), and the launch of **`Cozystack` `Blockstor`** (Aug 2026), a clean-room Go Kubernetes-CRD **LINSTOR-compatible** controller that eliminates LINSTOR's external DB and polling bottlenecks.

## Architecture & Evolution

- **Talos Linux + `Image Factory` + `Piraeus Operator v2`**:
  - Talos strips SSH and shells, exposing only an mTLS gRPC API. Kernel modules (`siderolabs/drbd`, `siderolabs/util-linux-tools`, `drbd` with `usermode_helper=disabled`, `drbd_transport_tcp`, `dm-thin-pool`) are baked into exact-kernel-matched images via **Talos Image Factory**.
  - **Piraeus Operator v2** (`oci://ghcr.io/piraeusdatastore/piraeus-operator/piraeus`) deploys LINSTOR controller/satellites + `linstor.csi.linbit.com` CSI snapshots and powers live-migrating KubeVirt VMs in **Cozystack**.
- **`Cozystack` `Blockstor` (Aug 4, 2026)**:
  - Rewrites LINSTOR's request-polling controller in Go (~94k LOC + 170k LOC Go tests + 89 Talos/QEMU E2E DRBD scenarios) using **Kubernetes CRDs + `controller-runtime` reconcilers** (`blockstor-controller`, stateless `blockstor-apiserver`, `blockstor-satellite` DaemonSet).
  - Speaks the **exact LINSTOR REST API**—so `linstor` CLI, `linstor-csi`, and `piraeus-operator` work unmodified—with **no external database**, **no in-memory state loss on controller restart**, `DRBD -> LUKS -> STORAGE` (LVM/ZFS thin), tie-breaker quorum, and `zfs send/recv` snapshot shipping.

## Design Trade-Offs & Failure Modes

- **Critical Production Bug — `DRBD 9.3.1` + `kTLS` (`LINBIT/drbd#134`, May 10, 2026)**:
  - On **Talos `1.13.0`** (kernel `6.18.24-talos`, Clang 22 ThinLTO) running `ZFS thin zvol -> LUKS -> DRBD 9.3.1 -> XFS` with **`tls yes` (`kTLS`)**, DRBD `9.3.x`'s new compound-page `MSG_SPLICE_PAGES` send path triggers `tls_sw_sendmsg` kernel WARNs -> `BUG: Bad page state` -> `force-io-failures` cascading across all 3 cluster peers within 3 minutes upon any DRBD peer reconnect/renegotiation (e.g., StorageClass apply or satellite restart).
  - Mitigation: avoid `kTLS` with `DRBD 9.3.1` on Linux `6.18.x` or stay on **`DRBD 9.2.16` (Talos `1.12.7`)** until fixed upstream.
- **`Blockstor` Remaining Risk**: Cozystack candidly names the **DRBD kernel layer** (satellite filesystem attachment, split-brain recovery, real sync edge cases) as `Blockstor`'s primary remaining hardening frontier.

## Cross-Platform, Wasm & Android Implications

- Strictly bare-metal / VM Linux Kubernetes infrastructure (`amd64`/`arm64`), serving as the durable persistent-volume substrate beneath stateful databases and services.

## Concrete Relevance to `developing-today/code`

- **Homelab & `fleet` Bare-Metal Storage**: When deploying **[Talos Linux + DRBD/LINSTOR or `Blockstor` on homelab nodes](talos-linstor-blockstor-homelab-k8s-storage.md)**, bake `siderolabs/drbd` via Image Factory, audit DRBD `9.3.x` + `kTLS` before enabling `tls yes`, and track `Blockstor` as a zero-DB LINSTOR controller alternative.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Talos Image Factory `siderolabs/drbd` extension & `Piraeus Operator v2` OCI chart (`oneuptime.com`, Mar–May 2026), Terraform Proxmox Talos+Piraeus module (`usermode_helper=disabled`, `haferbeck/kubernetes/proxmox`, Nov 5, 2026), `LINBIT/drbd#134` (`Talos 1.13.0` / kernel `6.18.24` / `DRBD 9.3.1` `MSG_SPLICE_PAGES` + `kTLS` `tls_sw_sendmsg` -> `Bad page state` -> `force-io-failures` 3-minute cluster cascade, May 10, 2026), and `Cozystack` `Blockstor` architecture/test counts (Aug 4, 2026) are verified from primary GitHub issues and engineering blogs.

## Primary Citations

- [Cozystack Blog — `Blockstor`: A CRD-Backed, LINSTOR-Compatible Storage System for Kubernetes (Aug 4, 2026)](https://cozystack.io/blog/2026/08/blockstor-linstor-compatible-storage-for-kubernetes/)
- [GitHub — `LINBIT/drbd#134`: Kernel `Bad page state` Cascade on `drbd_transport_tcp` + `kTLS` in `DRBD 9.3.1` / `Talos 1.13.0` (May 10, 2026)](https://github.com/LINBIT/drbd/issues/134)
- [OneUptime — Configuring `LINSTOR` (`Piraeus Operator v2`) & `Image Factory` DRBD Modules on `Talos Linux` (Mar–May 2026)](https://oneuptime.com/blog/post/2026-03-03-configure-linstor-storage-on-talos-linux/view)
- [Terraform Registry — `haferbeck/kubernetes/proxmox`: `Talos` + `Cilium` + `Piraeus`/`DRBD` Reference Config (Nov 5, 2026)](https://registry.terraform.io/modules/haferbeck/kubernetes/proxmox/latest)
