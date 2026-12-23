---
slug: linux-rust-profiling-samply-perf-bolt-pgo
title: "Rust Profiling & Binary Optimization Playbook (samply, perf, Frame Pointers, PGO & BOLT)"
category: software-tools
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - rust-performance-engineering-linker-pgo-readelf-btrfs-2026.md
---

# Rust Profiling & Binary Optimization Playbook (`samply`, `perf`, Frame Pointers, `PGO` & `BOLT`)

## Starter Summary

Extends our [2026 performance-engineering verification discipline](rust-performance-engineering-linker-pgo-readelf-btrfs-2026.md) into a repeatable Nix/Cargo workflow for CPU profiling (`samply`/`perf` with `-C force-frame-pointers=yes`) and `PGO`/`BOLT` release builds.

## Key Questions for `r2` Promotion

1. **Low-Overhead Release Symbols**: Standardize a `[profile.profiling]` (`debug = "line-tables-only"`, `force-frame-pointers=yes`) across `developing-today/code`.
2. **`cargo-pgo` + `BOLT` ROI**: Measure real throughput lift on `id-codec` and `super` hot loops.

## Primary Citations

- [arXiv `2608.23228` — `mold` Ablation Study (Aug 24, 2026)](https://arxiv.org/html/2608.23228v1)
