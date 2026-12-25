# Research Library Status — Lane 3 (`languages-apps-runtimes`), Batch 049

- **Batch ID**: `research-library-lane3-b049-v1`
- **Date**: `2026-12-23`
- **Base Commit**: `2c9fb1c326e212c7d2956a0db0dd206e1379e058`
- **Tracking**: `Refs #20785`
- **Scope**: Rust/Zig ABI Boundaries & Dynamic Linking, Pure-Rust SIMD Linear Algebra vs. OpenBLAS, and High-Performance Allocators

## Completed in Batch 049

| Artifact                                                                                                                                                                                                                                                                         | Tier           | Topic                                                                                                                                         |
| :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------- | :-------------------------------------------------------------------------------------------------------------------------------------------- |
| [`stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md`](./languages-apps-runtimes/stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md) | `r2` (New)     | `stabby` `72.1.16` & Rust ABI-stable plugin boundaries (`IStable` niches, vtables, `DynFuture`, `StabbyLibrary`/`libloading`, Safe Linking)   |
| [`faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md`](./languages-apps-runtimes/faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)         | `r2` (New)     | `faer` `0.24.4` vs. OpenBLAS `0.3.33`: pure-Rust arbitrary-stride SIMD linear algebra & hermetic Nix/Wasm/Android builds                      |
| [`mimalloc-v361-to-v372-oct-nov-2026-refresh-mte-pac-tagging-tiered-mi-secure-theap-exit-fixes-and-wasi-footprint-2026.md`](./languages-apps-runtimes/mimalloc-v361-to-v372-oct-nov-2026-refresh-mte-pac-tagging-tiered-mi-secure-theap-exit-fixes-and-wasi-footprint-2026.md)   | `r2` (Refresh) | `mimalloc` `v3.6.1`–`v3.7.2` (Oct–Nov 2026): MTE/PAC tagging, tiered `MI_SECURE=MINIMAL`/`BASIC`, `#1518` `theap` exit fixes, WASI reductions |
| [`starter-stabby-72-abi-stable-rust-plugins-vs-c-abi-and-wasm-components-2026.md`](./languages-apps-runtimes/starter-stabby-72-abi-stable-rust-plugins-vs-c-abi-and-wasm-components-2026.md)                                                                                     | `r1`           | Starter: `stabby` 72 ABI-stable Rust plugins vs. C ABI and Wasm components                                                                    |
| [`starter-faer-0244-pure-rust-simd-linear-algebra-vs-openblas-for-nix-and-wasm-2026.md`](./languages-apps-runtimes/starter-faer-0244-pure-rust-simd-linear-algebra-vs-openblas-for-nix-and-wasm-2026.md)                                                                         | `r1`           | Starter: `faer` 0.24.4 pure-Rust SIMD linear algebra vs. OpenBLAS for Nix and Wasm                                                            |
| [`starter-mimalloc-v372-tiered-secure-modes-and-rust-global-allocator-upgrade-2026.md`](./languages-apps-runtimes/starter-mimalloc-v372-tiered-secure-modes-and-rust-global-allocator-upgrade-2026.md)                                                                           | `r1`           | Starter: `mimalloc` v3.7.2 tiered secure modes and Rust global allocator upgrade                                                              |

## Audit & Hygiene

- File-disjoint additive batch (7 new files, 0 modifications to existing files; 2 new deep dives + 1 late-2026 refresh + 3 bidirectional starters + status).
- Cross-linked to OpenBLAS `0.3.30`–`0.3.33`, Google Highway/`pulp`, Rust Allocators 2026, `bindgen`/`cbindgen`, `diplomat`, `patchelf`, and Extism/Wasmtime WIT.
- `git diff --cached --check` clean; `git apply --check` clean against `2c9fb1c326e212c7d2956a0db0dd206e1379e058`.

## Queued for Next Batch (`lane3-b050`)

1. **Zig `0.17` Self-Hosted x86-64 Backend & Incremental Compilation (`2026`)**: Build-time gains, debug-info parity, and impact on the Roc Zig compiler rewrite and `libghostty-vt`.
2. **`snmalloc` (`0.6`–`0.7`, `2025`–`2026`)**: Microsoft's message-passing multi-threaded allocator vs. `mimalloc v3.7.2` for cross-thread producer/consumer workloads.
3. **Android NDK `r28`–`r29` & `cargo-ndk` (`2025`–`2026`)**: 16 KB page alignment, `libcxx` static/shared ABI pitfalls, and Rust/Zig `.so` packaging for `id` and `roc-arcade-program`.
