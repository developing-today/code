# `mimalloc` v3.7.2 (Nov 30, 2026 Refresh): `theap` Exit UAF Fixes, `MI_ENV_PREFIX` Multi-Instance Isolation & C++23/DLL ABI

- **Slug**: `mimalloc-v372-nov-2026-theap-exit-fixes-mi-env-prefix-and-swift-c23-abi-2026-refresh`
- **Category**: Memory Allocators, DLL/Shared-Library Isolation & Rust/C/Wasm Runtimes
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [`mimalloc` v3.7.2 `MI_ENV_PREFIX` & Thread-Exit Audit for `id` Plugins Starter](./mimalloc-v372-env-prefix-and-thread-exit-audit-for-id-starter.md)
  - [`mimalloc` v3.6.1–v3.7.2 MTE/PAC Tagging, Tiered `MI_SECURE` & WASI Footprint (2026)](./mimalloc-v361-to-v372-oct-nov-2026-refresh-mte-pac-tagging-tiered-mi-secure-theap-exit-fixes-and-wasi-footprint-2026.md)
  - [Rust Allocators 2026: jemalloc, `mimalloc` v3, pprof & musl/glibc RSS Tradeoffs](./rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

On **November 30, 2026**, Microsoft shipped **`mimalloc v3.7.2`** (alongside legacy maintenance releases `v2.5.5` and `v1.15.5`), capping a pivotal 2026 `v3` stabilization cycle (~12k LOC core, true cross-thread first-class heaps, MTE support) with critical **thread-exit safety fixes**, **multi-instance DLL isolation (`MI_ENV_PREFIX`)**, **C++23 sized-deallocation alignment**, and **Emscripten/Swift** improvements ([microsoft/mimalloc](https://github.com/microsoft/mimalloc), [mimalloc 2026 Release History](https://repo.tinix.ai/en/project/microsoft-mimalloc-a2fb70f7-deea-4de8-bddb-0a1e3dffadfd)).

## 2. Key `v3.0` → `v3.7.2` Highlights for Multi-Language & DLL Boundaries

| Feature / Fix                                   | Version                      | Concrete Impact                                                                                                                                                                                                                               |
| ----------------------------------------------- | ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Thread-Exit `theap` UAF & Detached Fallback** | `v3.7.2` (`#1518`)           | Fixed releasing cached `theap` and use-after-free of deleted default `theap` at thread exit; uses on-demand detached `theap` for allocations occurring _after_ `mi_thread_done`                                                               |
| **Callback Lock Reentrancy & Stat-Merge Race**  | `v3.7.2` (`#1525`, `#1524`)  | Allows lock reentrancy to prevent deadlocks triggered by user callbacks; fixes race on heap stat merging and makes heap visitors robust to concurrent alloc/free                                                                              |
| **`MI_ENV_PREFIX` Multi-Instance Isolation**    | `v3.7.2` (`#1520`, v1/v2/v3) | Lets multiple statically linked `mimalloc` instances inside one process (e.g., host + native DLL plugin) use distinct environment prefixes without colliding                                                                                  |
| **C++23 & Sized Realloc ABI**                   | `v3.7.2` (`#1503`)           | Renamed `mi_free_size` → `mi_free_sized` for C++23 parity; added `mi_rezalloc_*` taking `oldsize`/`oldcount` with `_sized` binary-compatible entry points                                                                                     |
| **DLL Load/Unload, Windows TLS & THP**          | `v3.0`–`v3.2` (2026)         | Clean DLL load/unload with statically linked `mimalloc`; extended Windows TLS slots `64 → 1088`; `MIMALLOC_ALLOW_THP` enabled by default **except Android** (auto-sets `MIMALLOC_MINIMAL_PURGE_SIZE=2MiB`); separate page metadata by default |

## 3. Concrete Relevance to `developing-today/code`

- **Rust + C/Zig Plugin Host Safety (`id`, `fleet`, `super`)**: The `v3.7.2` thread-exit `theap` UAF fix (`#1518`) directly protects Rust/C++ services where TLS/FLS destructors allocate during thread teardown, while **`MI_ENV_PREFIX`** enables clean allocator tuning isolation if a host binary and a loaded native DLL both embed `mimalloc` statically.
- **Android & Emscripten**: Note that `MIMALLOC_ALLOW_THP` defaults off on Android to avoid huge-page RSS bloat, and `v3.7.2` further improves Emscripten/Wasm allocation paths.

## 4. Primary Citations

- [microsoft/mimalloc Repository & `v3.7.2` Release Notes (Nov 30, 2026)](https://github.com/microsoft/mimalloc)
- [microsoft/mimalloc 2025–2026 `v3.0`–`v3.3.2` Changelog Archive](https://repo.tinix.ai/en/project/microsoft-mimalloc-a2fb70f7-deea-4de8-bddb-0a1e3dffadfd)
