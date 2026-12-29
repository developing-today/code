---
title: "LLVM MemPGO (MemProf), TCMalloc Hot/Cold Heap Layout & Static Data Partitioning (2026)"
lane: "languages-apps-runtimes"
batch: "lane3-b062"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
tags:
  - "llvm"
  - "mempgo"
  - "memprof"
  - "tcmalloc"
  - "pgo"
  - "lld"
  - "performance"
---

# LLVM MemPGO (MemProf), TCMalloc Hot/Cold Heap Layout & Static Data Partitioning (2026)

## Executive Summary

**LLVM MemPGO** (Profile-Guided Memory Optimization, powered by **MemProf**) extends traditional CPU/branch PGO into the memory hierarchy by profiling allocation **hotness**, **lifetime**, and **access density across calling contexts** ([LLVM MemPGO Docs](https://llvm.org/docs/MemPGO.html)). Armed with a schema-based indexed memory profile (`llvm-profdata merge --memprof-version=4`) and ThinLTO/Full LTO context disambiguation, LLVM drives two complementary optimizations:

1. **Heap Layout Optimization**: Lowers allocation calls into hot/cold allocator hints (e.g., `__size_returning_new_hot_cold`, tracked in upstream LLVM `MemProfUse.cpp` and Dec 2026 `libc++` issue `#250647`) consumed by allocators like **TCMalloc** to co-locate short-lived/hot objects separately from cold allocations ([LLVM #250647](https://github.com/llvm/llvm-project/issues/250647), [LLVM MemPGO Docs](https://llvm.org/docs/MemPGO.html)).
2. **Static Data Partitioning**: Splits hot and cold global variables, jump tables, and constant pools into `.hot` and `.unlikely` sections (such as `.rodata.hot` and `.data.rel.ro.hot`) to shrink working-set pages and improve dTLB locality.

This note complements our allocator and linker performance tracks ([`snmalloc` 0.7.0–0.7.6 vs. `mimalloc`/`jemalloc`](./snmalloc-070-to-076-and-snmalloc-rs-2025-2026-message-passing-allocator-pac-hardening-gwp-asan-and-vs-mimalloc-jemalloc-2026.md), [Wild Linker & `libwild` vs. `lld`/`mold`](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)).

## Pipeline & Compiler Flags

| Stage                           | Flags / Tools                                                                | Role                                                                                                                                                                                                                     |
| ------------------------------- | ---------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **1. Instrumentation**          | `-fmemory-profile` + `-gmlt` + `-fdebug-info-for-profiling` + frame pointers | Records `Frame` (GUID, line, col), `CallStack`, and `MemInfoBlock` allocation telemetry via `compiler-rt/test/memprof` shadow memory                                                                                     |
| **2. Profile Merge**            | `llvm-profdata merge --memprof-version=4`                                    | Converts raw/YAML profiles (including symbolized data access profiles for globals) into an indexed `.memprofdata` file                                                                                                   |
| **3. Context Disambiguation**   | **ThinLTO** (preferred) or Full LTO + `memprof-use`                          | Clones shared allocation wrappers (e.g., `allocate()`) along hot vs. cold call paths so hot callers pass hot hints while cold callers pass cold hints                                                                    |
| **4. Static Data Partitioning** | `-fpartition-static-data-sections` + LLD `-Wl,-z,keep-data-section-prefix`   | Emits `.hot` / `.unlikely` section prefixes (`StaticDataSplitter` / `StaticDataAnnotator`) while keeping `.data.rel.ro.hot` and `.data.rel.ro.unlikely` inside a **single RELRO segment** for glibc loader compatibility |

Sources: [LLVM MemPGO Docs](https://llvm.org/docs/MemPGO.html), [LLVM #250647](https://github.com/llvm/llvm-project/issues/250647).

## Design Trade-Offs & Failure Modes

- **Allocator Coupling**: Heap layout optimization requires an allocator exposing hot/cold hint entry points (such as **TCMalloc**'s hot/cold tiering; see [TIDYING UP / HADES, 2025](https://research.cs.wisc.edu/wind/Publications/joint/dimes25-banakar.pdf)). Without TCMalloc or a hot/cold-aware allocator, heap hints degrade to no-ops—though **Static Data Partitioning** still yields TLB/page-cache wins independently!
- **Linker & Loader Constraints (`glibc` RELRO)**: `-Wl,-z,keep-data-section-prefix` is currently **LLD-specific**. Without it, LLD merges `.hot`/`.unlikely` suffixes back into standard sections, or—if split naively into multiple `PT_GNU_RELRO` segments—breaks `glibc` dynamic loaders that expect a single RELRO segment ([LLVM MemPGO Docs](https://llvm.org/docs/MemPGO.html)).
- **ThinLTO Build Cost & Profile Drift**: Context disambiguation depends on ThinLTO/Full LTO and representative production traces; stale call-stack profiles can misclassify warm allocations as cold.

## Relevance to `Fleet`, `id`, and `Launchpad`

- **Immediate Win Without Switching Allocators**: Static Data Partitioning (`-fpartition-static-data-sections` + LLD `-Wl,-z,keep-data-section-prefix`) can be benchmarked on C++/Rust-LLVM server binaries in `Fleet` even before adopting TCMalloc (see [LLVM MemPGO & LLD RELRO Starter](./llvm-mempgo-static-data-partitioning-and-lld-relro-for-fleet-starter.md)).
- **Allocator Strategy**: For long-running `Fleet` daemons (`id` sync nodes, NATS/broker proxies), evaluate whether TCMalloc + MemPGO beats `mimalloc`/`snmalloc` on p99 tail latency and RSS fragmentation.

## References

- [MemPGO: Profile-Guided Memory Optimization for LLVM](https://llvm.org/docs/MemPGO.html)
- [LLVM Issue #250647: `libc++` Operator `new` Changes for `__new_at_least` & `_hot_cold` Lowering (Dec 2026)](https://github.com/llvm/llvm-project/issues/250647)
- [Tidying Up the Address Space (HADES / TCMalloc Hot-Cold Hints)](https://research.cs.wisc.edu/wind/Publications/joint/dimes25-banakar.pdf)
