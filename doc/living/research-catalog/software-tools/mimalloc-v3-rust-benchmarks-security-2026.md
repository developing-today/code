---
slug: mimalloc-v3-rust-benchmarks-security-2026
title: "mimalloc v3 (v3.6–v3.7.2, Late 2026) for Rust: Benchmarks, THP/Purge Pitfalls, MTE Guard Pages & rustfs-mimalloc"
category: software-tools
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - rust-allocator-benchmark-mimalloc-jemalloc-system.md
  - ../crosscutting/latency-ladder.md
---

# `mimalloc v3` (`v3.6`–`v3.7.2`, Late 2026) for Rust: Benchmarks, THP/Purge Pitfalls, MTE Guard Pages & `rustfs-mimalloc`

## Summary

Between October and November 2026, Microsoft shipped **`mimalloc v3.6.0` through `v3.7.2`** with separated heap metadata, exclusive arenas, thread-local `theap` APIs, always-on profiling, `-DMI_SECURE=MINIMAL`/`BASIC` guard pages, initial ARM **MTE/PAC** memory tagging, and first-party Rust/Swift support. However, an independent November 2026 Rust production evaluation (Fluree) demonstrates that **`v3` is NOT an unconditional upgrade over `v2.2.4`**: while `v3.7.0` boosted concurrent reads under write load by **+21–28%**, it regressed read-only BSBM queries by **10–19%** and exposed THP, purge-delay, and macOS TLS pitfalls that require workload-specific [benchmarking](rust-allocator-benchmark-mimalloc-jemalloc-system.md).

## Architecture & Evolution

- **`mimalloc v3` Core Architecture (`v3.6.0`–`v3.7.2`, Oct–Nov 2026)**:
  - Separates allocator metadata from heap objects (improving cache locality and enabling `-DMI_SECURE=MINIMAL` guard pages around all metadata at ~1% overhead, plus `BASIC` free-list encoding + double-free detection).
  - Adds exclusive arenas, `theap` (thread-local heap) management with teardown use-after-free fixes (`v3.7.2`), `MI_ENV_PREFIX` for multiple mimalloc instances in one process, C23 `free_sized`, `MADV_DONTNEED` cross-thread huge-page resets (`v3.7.1`), and initial ARM MTE/PAC tagging (`v3.7.0`, e.g., Apple M5).
- **Independent Rust Production Benchmarks (Fluree, Nov 2026)**:
  - **Write + Indexing Soak**: `v3.7.0 + THP fix` delivered **58.3–59.2 reads/s** (+21–28% over `v2.2.4`'s `45.6–46.1 reads/s`) and lower median write latency (**10.6–10.9ms** vs. `12.1–12.4ms`).
  - **Read-Only BSBM & DBLP Regressions**: `v3.7.0` was **10–19% slower** on read-only BSBM (Q2 ran 2x slower; repeat variance widened to 10% vs. `<= 2%` on `v3.4.5`), and regex queries regressed 11–26% across all tested v3 builds.
- **Rust Crate Landscape (`rustfs-mimalloc`, Dec 2026)**:
  - Official `mimalloc` crates.io releases lagged behind `v3.7.x`; `houseme/rustfs-mimalloc` targets V3 exclusively (`v3.7.3` dev) with layout-aware `#[inline(always)]` dispatch, configurable TLS (avoiding forced `initial-exec`), and full Heap/Arena/Options/Stats APIs.

## Design Trade-Offs & Failure Modes

- **Purge Delay Drift**: Effective arena memory-return delay jumped from `100ms` (`v2.2.4`) to `1000ms` (`v3.4.5`) and `4000ms` (`v3.7.0`), inflating RSS under bursty workloads unless tuned.
- **THP Bug (`#1502`)**: `v3.5.0`–`v3.7.0` missed Transparent Huge Page hints on direct OS page allocations (faulting 4 KiB pages and hurting heavy joins); fixed in `v3.7.1`.
- **macOS Dual-Copy TLS Crash (`#1327`)**: On macOS, two `mimalloc v3` copies in the same process (e.g., a Rust Python extension inside CPython 3.14) share fixed TLS slots and can crash unless isolated or on patched releases.

## Cross-Platform, Wasm & Android Implications

- Supports Linux, macOS, Windows, ARM, RISC-V, musl, WASI/Emscripten (reduced memory in `v3.6.1`), and ARM64EC; use `rustfs-mimalloc` or system/jemalloc selectively per target rather than forcing `initial-exec` TLS inside dynamically loaded `.so`/`.dylib` plugins.

## Concrete Relevance to `developing-today/code`

- **Rust Services (`id`, `fleet`, `super`, `atlas`)**: Never flip global allocators blindly—benchmark `mimalloc v2` vs `v3.7.2+` vs `tikv-jemallocator` on realistic mixed read/write profiles, explicitly tune arena purge delay on memory-constrained nodes, and avoid `initial-exec` TLS in any `cdylib` plugin or Python/Android `.so`.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `mimalloc v3.6.0`–`v3.7.2` changelogs (`microsoft/mimalloc`), Fluree's November 2026 empirical benchmarks (`v2.2.4` vs `v3.4.5` vs `v3.7.0`, `#1502` THP regression, `#1327` macOS CPython 3.14 TLS conflict, purge-delay shifts), and `houseme/rustfs-mimalloc` design details (Dec 2026) are verified from primary repos and published benchmark tables.

## Primary Citations

- [GitHub — microsoft/mimalloc (`v3.6.0`–`v3.7.2` Release Notes)](https://github.com/microsoft/mimalloc)
- [Fluree Labs — Memory Allocator: mimalloc v3 Evaluation (Nov 2026)](https://labs.flur.ee/docs/db/design/mimalloc-v3-evaluation)
- [GitHub — houseme/rustfs-mimalloc (V3-Only Rust Wrapper, Dec 2026)](https://github.com/houseme/rustfs-mimalloc)
