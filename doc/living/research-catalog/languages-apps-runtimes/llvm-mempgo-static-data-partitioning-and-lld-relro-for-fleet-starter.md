---
title: "LLVM MemPGO Static Data Partitioning & LLD RELRO Benchmark for `Fleet` (Starter)"
lane: "languages-apps-runtimes"
batch: "lane3-b062"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
---

# LLVM MemPGO Static Data Partitioning & LLD RELRO Benchmark for `Fleet` (Starter)

> **Status**: `r1` starter draft seeded from [LLVM MemPGO (MemProf), TCMalloc & Static Data Partitioning (2026)](./llvm-mempgo-memprof-tcmalloc-and-static-data-partitioning-2026.md).

## Goal
Benchmark **LLVM MemPGO** Static Data Partitioning (`-fpartition-static-data-sections` + LLD `-Wl,-z,keep-data-section-prefix`) and optional **TCMalloc** hot/cold heap hints against our baseline `mimalloc` / `snmalloc` builds ([`snmalloc` 0.7.0–0.7.6](./snmalloc-070-to-076-and-snmalloc-rs-2025-2026-message-passing-allocator-pac-hardening-gwp-asan-and-vs-mimalloc-jemalloc-2026.md)).

## Open Design Questions
- Verify single `PT_GNU_RELRO` segment generation under `glibc` with `readelf -l` on LLD-linked binaries.
- Measure dTLB miss reduction and ThinLTO compile-time overhead in Nix CI.
