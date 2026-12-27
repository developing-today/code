---
slug: drbd-93-mainline-linux-kernel-impact-on-nixos-and-talos
title: "Tracking DRBD 9.3 Mainline Linux Kernel Landing for Zero-DKMS NixOS & Talos Linux Storage"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-01"
related_items:
  - drbd-931-compound-page-streaming-io-and-linux-upstream-merge-2026.md
  - ../software-tools/talos-linux-drbd-linstor-blockstor-cozystack-2026.md
---

# Tracking `DRBD 9.3` Mainline Linux Kernel Landing for Zero-DKMS NixOS & `Talos Linux` Storage

## Executive Summary

Mainline Linux has shipped the stagnant 2-node **`DRBD 8.4.11`** driver for eight years while LINBIT maintained multi-node **`DRBD 9.x`** exclusively out-of-tree. In 2026, two parallel milestones reshaped the storage roadmap for NixOS and `Talos Linux` clusters: **`DRBD 9.3.1`** (Mar 2026) introduced **compound-page streaming I/O** (reducing a `1 MiB` write from `256` individual `4 KiB` page allocations to `1` compound-page allocation), fixed `lb-tcp` multipath corruption, added 2PC attach safety, and set `DRBD 9.2.x` EOL for September 2026; concurrently, LINBIT launched the **upstream mainline Linux merge of `DRBD 9.3`** (Apr 2026 blogs targeting Linux `7.2`, followed by 7 upstream preparation patches in September 2026 raising socket buffers to `128 MiB` and max resync rates to `8 GiB/s`).

**Current Operational Reality (Dec 2026)**: Full `DRBD 9.3` has **not yet completed its mainline in-tree replacement**—the September 2026 series was explicitly a preparation tranche ahead of the full `DRBD 9` code submission. As of late December 2026, `nixos-unstable` ships **`drbd-9.3.4`** as an out-of-tree kernel module package, while **`Talos Linux`** (now tracking Linux `7.3.10` / Kubernetes `1.38.0` / `containerd 2.3.9`) still requires version-matched out-of-tree system extensions via `siderolabs/extensions` / Image Factory until the complete `DRBD 9.3` tree lands upstream.

## Architecture, Protocol Mechanics & 2026 Evolution

### 1. Compound-Page Streaming I/O (`DRBD 9.3.1` → `9.3.4`)

- **Memory Allocation Bottleneck Eliminated**: Under `DRBD 9.2.x` and earlier, receiving a `1 MiB` replicated write over 10GbE/25GbE/RDMA required up to `256` separate `4 KiB` kernel page allocations and page-table updates. `DRBD 9.3.1` allocates a single Linux **compound page**, cutting slab/allocator contention and CPU cycles per replicated megabyte.
- **Replication Correctness**: `9.3.1` enforced **two-phase commit (2PC)** on attach and symmetric missed end-of-resync detection, fixed `lb-tcp` chunk reassembly corruption across parallel TCP paths, added incremental resync for `LINSTOR` re-provisioned thin volumes, and enabled **`RXE` (software RoCE)** RDMA compatibility.

### 2. Mainline Upstreaming Trajectory (Apr–Dec 2026)

- **Why Upstreaming Matters Beyond Convenience**: As LINBIT detailed in April 2026, replacing in-tree `8.4.11` with `9.3` subjects `DRBD 9` to upstream kernel maintainer review, exotic architecture builds, and kernel CI bots, shrinking the out-of-tree patch delta nearly to 1:1 with mainline.
- **September 2026 Prep Tranche**: Seven upstream prep patches raised fast-network ceilings (**socket buffers up to `128 MiB`**, **maximum resync rate `8 GiB/s`**), refactored `drbd_interval` bitfields, and relocated network packet-name tables in preparation for the main `DRBD 9.3` submission.

## NixOS vs Talos Linux Operational Matrix (Dec 2026)

| Dimension                       | NixOS (`nixos-unstable` / Flakes)                                                                                    | `Talos Linux` (`siderolabs/talos`)                                                         | Zero-DKMS Mainline Impact Once Merged                                                   |
| :------------------------------ | :------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------- |
| Current `DRBD 9.3` Delivery     | Out-of-tree kernel module (`drbd-9.3.4` in `nixos-unstable`) pinned to `boot.kernelPackages`                         | Out-of-tree system extension via `siderolabs/extensions` / Image Factory schematic         | Built directly into stock kernel; zero out-of-tree build failures on minor kernel bumps |
| Kernel Upgrade Risk             | Kernel bumps (e.g., `6.12` → `6.18` / `7.x`) can break out-of-tree module compilation until nixpkgs patches catch up | Extension image digest must match exact Talos version (`v1.14.x` / Linux `7.3.10`)         | Atomic kernel upgrades with guaranteed `DRBD 9.3` ABI compatibility                     |
| High-Speed NVMe Replication     | `9.3.1`+ compound pages + `128 MiB` buffers + `8 GiB/s` resync ceiling saturate 10GbE/25GbE links                    | Same kernel datapath; pairs with `LINSTOR` CSI and Talos `PCRLockStatus` TPM volume gating | Identical in-tree performance without custom kernel overlay maintenance                 |
| Multi-Node Quorum & Split-Brain | Requires `DRBD 9` (`8.4` is strictly 2-node); 3+ nodes or diskless tie-breaker needed for quorum                     | Native 3-node Talos control-plane/worker quorum with `LINSTOR` + `drbd-reactor`            | Eliminates accidental fallback to 2-node in-tree `8.4.11`                               |

## Failure Modes, Trade-Offs & Benchmarks

1. **Out-of-Tree Module Drift on Rolling Kernels**: Until full `DRBD 9.3` merges into mainline, running `linuxPackages_latest` on NixOS with out-of-tree `drbd9` risks broken evals/rebuilds when internal VFS/block-layer structs change; pin an LTS or explicitly tested kernel series in Nix flakes until in-tree `9.3` ships.
2. **Talos TPM Volume-Wait Deadlock**: Recent Talos releases (`Linux 7.3.10`) delay CRI/kubelet startup until TPM PCR 11 locks after `STATE`, `EPHEMERAL`, and TPM-encrypted volumes come online (`talosctl get pcrlockstatus`). Misconfigured disk selectors for `DRBD`/`LINSTOR` backing disks can stall kubelet boot silently unless monitored.
3. **2-Node Split-Brain Without Quorum**: Migrating legacy `DRBD 8.4` 2-node pairs to `DRBD 9.3` without adding a 3rd diskless quorum tie-breaker node leaves split-brain recovery manual.
4. **Benchmark Nuances**: Vendor/partner tests report ~`8%` higher average throughput and ~`13%` lower `p50` latency on LINBIT Xeon Silver 4112 hardware, and a **`1.4 GB/s` → `2.0 GB/s` (`+43%`)** jump in SIOS RAM-disk `fio` tests (`9.2.7` → `9.3.1`). Real-world NVMe-over-10GbE throughput is wire-capped (~`1.15 GB/s`), so the primary win on 10GbE Threadripper nodes is **lower CPU utilization and tail latency**, while 25GbE/40GbE links capture the full throughput gain.

## Verified Facts vs Vendor Claims vs Speculation

- **Verified Facts**:
  - Mainline Linux historically ships `DRBD 8.4.11` (2-node only); LINBIT announced the `DRBD 9.3` upstreaming effort in April 2026 targeting Linux `7.2`, and submitted 7 preparation patches in September 2026 (socket buffers up to `128 MiB`, max resync rate `8 GiB/s`, `drbd_interval` bitfield replacement).
  - `DRBD 9.3.1` (Mar 2026) introduced compound-page streaming I/O, `lb-tcp` corruption fix, 2PC attach, and `RXE` RDMA compatibility, with `DRBD 9.2.x` planned EOL in September 2026.
  - `nixos-unstable` packages `drbd-9.3.4` (Dec 2026), and `Talos Linux` releases (tracking Linux `7.3.10` / Kubernetes `1.38.0` / `containerd 2.3.9`) continue to deliver out-of-tree kernel drivers via `siderolabs/extensions`.
- **Vendor / Partner Claims**:
  - LINBIT internal Xeon Silver 4112 (`+8%` throughput, `-13%` `p50` latency) and SIOS RAM-disk `fio` (`1.4` → `2.0 GB/s`, `+43%`) are vendor/partner-reported figures.
- **Speculation & Open Tracking**:
  - Exact mainline kernel version (`7.4`+ / `7.5`+) in which the complete `DRBD 9.3` driver replaces `8.4.11` in-tree remains open pending completion of upstream review after the September 2026 prep series.
  - Local Threadripper NVMe `fio` benchmarks over 10GbE/25GbE on homelab nodes remain to be run.

## Cross-Platform, Wasm & Android Implications

- Pure Linux kernel block-layer subsystem (`x86_64` / `aarch64`); no Wasm or Android runtime footprint, though `Fleet` storage stability directly underpins remote persistence for `id` and `Super` clients running on Android and browsers.

## Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`Fleet` & Homelab**: Pin NixOS `drbd-9.3.4` (or matching Talos Image Factory extension) on a tested kernel series today to get compound-page streaming I/O and `lb-tcp` fixes immediately, and switch to stock in-tree `DRBD` once the full `9.3` merge lands—pairing with `Kubernetes v1.36+` `VolumeGroupSnapshot` for atomic multi-PVC backups.
- **`id`, `Super`, `Launchpad` & `Roc`**: Reliable, low-jitter replicated NVMe block storage on `Fleet` provides fast persistent backing volumes for `Launchpad` Nix binary caches, `Super` state stores, and self-hosted `id` relay/index services without cloud block-storage egress costs.

## Primary Citations

- [LINBIT Blog — Merging `DRBD-9.3` into the Linux Upstream (Apr 12, 2026)](https://linbit.com/blog/merging-drbd-9-3-into-the-linux-upstream/)
- [LINBIT Blog — Working to Put `DRBD 9` in the Mainline Linux Kernel (Apr 27, 2026)](https://linbit.com/blog/working-to-put-drbd-9-in-the-mainline-linux-kernel/)
- [LINBIT Blog — Replication Speed & CPU Efficiency Improvements in `DRBD 9.3.1` (Mar 25, 2026)](https://linbit.com/blog/replication-speed-and-cpu-efficiency-improvements-in-drbd-9-3-1/)
- [TechAIWire — `DRBD 9` Edges Toward Mainline Linux with 7 Prep Patches (Sep 27, 2026)](https://dev.to/techaiwire/drbd-9-edges-toward-mainline-linux-with-7-prep-patches-4kja)
- [GitHub — `siderolabs/talos` Releases (Linux `7.3.10`, `PCRLockStatus`)](https://github.com/siderolabs/talos/releases)
- [GitHub — `siderolabs/extensions` (Talos System Extensions)](https://github.com/siderolabs/extensions)
- [Companion Catalog Article — `DRBD 9.3.1` Compound-Page Streaming I/O](./drbd-931-compound-page-streaming-io-and-linux-upstream-merge-2026.md)
- [Companion Catalog Article — Talos Linux, DRBD/LINSTOR & Cozystack](../software-tools/talos-linux-drbd-linstor-blockstor-cozystack-2026.md)
