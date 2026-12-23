---
slug: drbd-931-compound-page-streaming-io-and-linux-upstream-merge-2026
title: "DRBD 9.3.1 (Mar 2026): Compound-Page Streaming I/O (+43% RAM-Disk Throughput), DRBD 9.2 EOL & Merging 15 Years of DRBD 9.3 into Upstream Linux"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - drbd-93-mainline-linux-kernel-impact-on-nixos-and-talos.md
---

# `DRBD 9.3.1` (Mar 2026): Compound-Page Streaming I/O (`+43%` RAM-Disk Throughput), `DRBD 9.2` EOL & Merging 15 Years of `DRBD 9.3` into Upstream Linux

## Summary

In Spring 2026, **LINBIT** shipped **`DRBD 9.3.1`** (Mar 2026)—modernizing Linux kernel I/O buffer allocation with **compound-page "streaming I/O"** (cutting `1 MiB` write allocations from `256` single `4 KiB` calls to `1` call), fixing `lb-tcp` multipath corruption and attach races, and announcing `DRBD 9.2.x` end-of-line for September 2026—and began **upstreaming ~15 years of `DRBD 9.3` changes into mainline Linux (`linux-next`)** to replace the ancient 2-node `drbd-8.4` driver currently in the kernel tree.

## Architecture & Evolution

- **Compound-Page Streaming I/O (`DRBD 9.3.1`, Mar 2026)**:
  - Previously, receiving a `1 MiB` write required up to `256` individual `4 KiB` kernel page allocations. `DRBD 9.3.1` allocates a single Linux **compound page**, slashing page-table and CPU overhead on high-speed NVMe/SSD replication links.
  - **Benchmarks**: LINBIT internal Xeon Silver 4112 tests showed ~`8%` higher average throughput and ~`13%` lower `p50` latency; partner SIOS `fio` RAM-disk tests (`9.2.7` -> `9.3.1`) jumped from **`1.4 GB/s` to `2.0 GB/s`** (~`+43%`) with sharply reduced latency.
- **Correctness & Transport Hardening (`9.3.1`)**:
  - Fixed `lb-tcp` data corruption when reassembling chunks split across parallel paths.
  - Enforced **two-phase commit (2PC)** on attach and symmetric missed end-of-resync detection, closing inconsistent replication state races.
  - Added incremental resync handling for `LINSTOR` re-provisioned thin volumes and **`RXE` (software RoCE)** RDMA compatibility.
- **Mainline Linux Kernel Upstreaming (Apr 12, 2026)**:
  - Upstream Linux still ships `drbd-8.4` (2-node only). LINBIT is now pushing **`DRBD 9.3`** (multi-peer, quorum, modern transport) through `linux-next` alongside `linstor-server 1.33.2` and `LINSTOR GUI v2.4.0`.

## Design Trade-Offs & Failure Modes

- **Out-of-Tree Kernel Module Friction (Until Mainline Lands)**: Until `DRBD 9.3` reaches stable mainline Linux releases, NixOS and Talos Linux clusters must still pin out-of-tree `drbd9` kernel modules or Image Factory schematics carefully across kernel upgrades.

## Cross-Platform, Wasm & Android Implications

- Linux kernel block-layer replication (`amd64`/`arm64`); once `DRBD 9.3` lands in mainline Linux, NixOS, Talos Linux, and XCP-ng will gain zero-DKMS multi-node block replication out of the box!

## Concrete Relevance to `developing-today/code`

- **NixOS & Talos Storage**: Track **[`DRBD 9.3` mainline Linux kernel landing for NixOS & Talos homelab](drbd-93-mainline-linux-kernel-impact-on-nixos-and-talos.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `DRBD 9.3.1` compound-page streaming I/O, `lb-tcp` corruption fix, 2PC attach, `RXE` compatibility, `9.2.x` planned final release Sep 2026, `linstor-server 1.33.2`, and `DRBD 9.3` `linux-next` upstreaming effort (Apr 12, 2026) are verified from `forums.linbit.com` (Mar 9, 2026) and `linbit.com/blog/` (Mar 25 & Apr 12, 2026).
- **Vendor / Partner Benchmarks**: `8%` throughput / `13%` p50 latency (LINBIT) and `1.4 -> 2.0 GB/s` RAM-disk `fio` (SIOS) are vendor/partner-reported figures.

## Primary Citations

- [LINBIT Blog — Merging `DRBD-9.3` into the Linux Upstream (Apr 12, 2026)](https://linbit.com/blog/merging-drbd-9-3-into-the-linux-upstream/)
- [LINBIT Blog — Replication Speed & CPU Efficiency Improvements in `DRBD 9.3.1` (Mar 25, 2026)](https://linbit.com/blog/replication-speed-and-cpu-efficiency-improvements-in-drbd-9-3-1/)
- [LINBIT Community — `drbd-9.3.1` and `drbd-9.2.17` Release Announcement (Mar 9, 2026)](https://forums.linbit.com/t/drbd-9-3-1-and-drbd-9-2-17/1170)
