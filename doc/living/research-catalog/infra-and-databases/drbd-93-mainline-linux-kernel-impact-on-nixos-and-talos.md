---
slug: drbd-93-mainline-linux-kernel-impact-on-nixos-and-talos
title: "Tracking DRBD 9.3 Mainline Linux Kernel Landing for Zero-DKMS NixOS & Talos Linux Storage"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - drbd-931-compound-page-streaming-io-and-linux-upstream-merge-2026.md
---

# Tracking `DRBD 9.3` Mainline Linux Kernel Landing for Zero-DKMS NixOS & `Talos Linux` Storage

## Starter Summary

Tracks [LINBIT's `DRBD 9.3` upstream Linux kernel merge and `9.3.1` compound-page streaming I/O](drbd-931-compound-page-streaming-io-and-linux-upstream-merge-2026.md) to eliminate out-of-tree kernel module breaks on NixOS and `Talos Linux`.

## Key Questions for `r2` Promotion

1. **Kernel Version Target**: Track which mainline Linux release (`6.16`+ / `6.17`+) first ships `DRBD 9.3` in-tree.
2. **Threadripper NVMe Benchmark**: Measure `DRBD 9.3.1` compound-page streaming I/O over 10GbE/25GbE NVMe links.

## Primary Citations

- [LINBIT Blog — Merging `DRBD-9.3` into the Linux Upstream (Apr 12, 2026)](https://linbit.com/blog/merging-drbd-9-3-into-the-linux-upstream/)
