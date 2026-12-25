# `mimalloc` `v3.6.1`–`v3.7.2` (Oct–Nov 2026 Refresh): MTE/PAC Tagging, Tiered `MI_SECURE`, `theap` Exit Fixes, and WASI/Rust Integration

- **Tier**: `r2` (Refresh Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3, Batch 049)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Refreshes**: [Rust Allocators 2026: jemalloc & `mimalloc` v3](./rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md)
- **Related Starter (`r1`)**: [`mimalloc` v3.7.2 Tiered Secure Modes and Rust Global Allocator Upgrade](./starter-mimalloc-v372-tiered-secure-modes-and-rust-global-allocator-upgrade-2026.md)
- **Related Catalog Entries**:
  - [Rust Global Allocator Benchmark: `mimalloc` v3 vs. jemalloc](./rust-global-allocator-benchmark-mimalloc-v3-vs-jemalloc-for-id-and-fleet.md)

## Executive Summary

Since our earlier 2026 allocator review, Microsoft shipped a major wave of **`mimalloc v3`** production releases — **`v3.6.1`** (Oct 30, 2026), **`v3.7.0`** (Nov 16, 2026), **`v3.7.1`** (Nov 24, 2026), and **`v3.7.2`** (Nov 30, 2026) — alongside parallel maintenance releases on `v2.5.5` and `v1.15.5` ([microsoft/mimalloc GitHub](https://github.com/microsoft/mimalloc)). The v3 branch (whose redesigned bitmap/atomic ownership model shares memory far more effectively across threads than v2, per [Issue #1170](https://github.com/microsoft/mimalloc/issues/1170)) now introduces **hardware MTE/PAC memory tagging**, **tiered low-overhead security modes (`MINIMAL` at ~1% and `BASIC`)**, critical **thread-exit use-after-free & lock-reentrancy fixes**, **reduced WASI/Emscripten memory usage**, and direct **Rust `realloc` memory-waste reductions**.

## Late-2026 Release Delta (`v3.6.1` → `v3.7.2`)

| Release      | Date         | Key Engineering & Security Changes                                                                                                                                                                                                                                                                                                                                                                               |
| :----------- | :----------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v3.6.1`** | `2026-10-30` | **`-DMI_SECURE=MINIMAL`** (~1% overhead: guard pages around all allocator metadata & guarded `mi_process_t` struct, without free-list encoding); **reduced memory usage on WASI & Emscripten** (`#1455`); C23 `free_sized(_aligned)` overrides (`#1470`); experimental CHERI support; improved fork support (`#1456`)                                                                                            |
| **`v3.7.0`** | `2026-11-16` | **Initial hardware MTE & PAC memory tagging** (e.g., Apple M5) and sealed post-init metadata; **less wasted memory on Rust `realloc`** (`#1488`); `arm64ec` cross-compile fix (`#1492`); improved backtraces (`#1489`)                                                                                                                                                                                           |
| **`v3.7.1`** | `2026-11-24` | **`MI_SECURE=BASIC`** (free-list encoding + double-free detection at modest overhead vs. full `SECURE`'s ~10% penalty); THP usage regression fix (`#1502`); lazy arena bitmaps; `MADV_DONTNEED` for cross-thread huge page resets (`#1510`); faster Rust crate + `MiMallocExcess` + dropped `dependency.dll` in Rust (`#1511`); ignore env options in `AT_SECURE` elevated processes                             |
| **`v3.7.2`** | `2026-11-30` | **Thread-exit safety fixes**: fixed UAF of deleted default `theap` & cached `theap` release at thread exit (`#1518`), on-demand detached `theap` after `mi_thread_done`; **lock reentrancy** preventing deadlocks from user callbacks (`#1525`); `MI_ENV_PREFIX` for multi-instance processes (`#1520`); C++23-aligned `mi_free_sized` & well-defined `mi_rezalloc_*` (`#1503`); initial Swift support (`#1527`) |

_Sources: [microsoft/mimalloc GitHub](https://github.com/microsoft/mimalloc), [Lib.rs — mimalloc](https://lib.rs/crates/mimalloc)._

## Why Tiered `MI_SECURE` & `v3.7.2` Matter for `id` and `fleet`

1. **Practical Security Without the 10% Tax**: Previously, enabling Rust `mimalloc` `features = ["secure"]` incurred roughly a **~10% throughput penalty** ([Lib.rs — mimalloc](https://lib.rs/crates/mimalloc)). With `v3.6.1`'s **`MINIMAL`** (~1% overhead protecting metadata via guard pages) and `v3.7.1`'s **`BASIC`** (adding encoded free lists + double-free detection), production `fleet` and `id` daemons can enable meaningful heap-metadata hardening by default.
2. **Thread-Exit & Multi-Instance Hygiene**: `v3.7.2`'s `#1518` (detached `theap` after `mi_thread_done`) and `#1520` (`MI_ENV_PREFIX`) directly eliminate subtle crashes when Rust worker threads tear down or when a plugin/shared library links its own `mimalloc` instance inside a host process.
3. **Wasm/WASI & Apple Silicon Forward Compatibility**: Reduced WASI/Emscripten memory overhead (`#1455`) makes `mimalloc v3` more viable in Wasm runtimes, while initial MTE/PAC tagging (`v3.7.0`) prepares native macOS/ARM64 builds for hardware-enforced memory tagging.

## Remaining Caveat to Watch

- **Multi-Threaded `fork()` Hangs**: Even with `v3.6.1`'s `#1456` fork improvements, open late-Nov 2026 upstream tracking notes that a child forked from a multi-threaded process under `v3` can still hang in edge cases ([microsoft/mimalloc Issues](https://github.com/microsoft/mimalloc/issues)). Avoid `fork()`-without-`exec()` in multi-threaded Rust services using `mimalloc v3` (prefer `posix_spawn` / `std::process::Command`).

## Primary Sources

- [microsoft/mimalloc — GitHub Repository & Release Changelog (`v3.6.1`–`v3.7.2`)](https://github.com/microsoft/mimalloc)
- [microsoft/mimalloc Issue #1170 — `v3` Branch Ownership Model & Production Status](https://github.com/microsoft/mimalloc/issues/1170)
- [Lib.rs — `mimalloc` Rust Crate Overview](https://lib.rs/crates/mimalloc)
- [microsoft/mimalloc Issues — Multi-Threaded `fork()` Tracking (Nov 2026)](https://github.com/microsoft/mimalloc/issues)
