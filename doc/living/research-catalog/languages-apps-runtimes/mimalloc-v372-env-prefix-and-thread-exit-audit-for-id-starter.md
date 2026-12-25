# `mimalloc` v3.7.2 `MI_ENV_PREFIX` & Thread-Exit Audit for `id` Plugins

- **Slug**: `mimalloc-v372-env-prefix-and-thread-exit-audit-for-id-starter`
- **Category**: Allocator Upgrade & Multi-Instance DLL Isolation
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Related Items**:
  - [`mimalloc` v3.7.2 (Nov 30, 2026 Refresh)](./mimalloc-v372-nov-2026-theap-exit-fixes-mi-env-prefix-and-swift-c23-abi-2026-refresh.md)
  - [Rust Global Allocator Benchmark: `mimalloc` v3 vs. `jemalloc` for `id` & `fleet`](./rust-global-allocator-benchmark-mimalloc-v3-vs-jemalloc-for-id-and-fleet.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary & Epistemic Classification

Upgrading `developing-today/code` Rust services and native plugin DLLs to **`mimalloc v3.7.2`** (released November 30, 2026) resolves two high-severity operational hazards—thread-exit `theap` use-after-free during TLS/FLS teardown (`#1518`) and cross-instance environment-variable collision (`MI_ENV_PREFIX`, `#1520`)—**but cannot be done safely via the `crates.io` `mimalloc` / `libmimalloc-sys` wrapper crates today**. As documented by Fluree's November 2026 production audit, `crates.io` `mimalloc 0.1.52` still bundles **`v3.3.2`**, which carries both a >4 GiB arena-fallback bug (fixed in `v3.4.1`) and a macOS shared-TLS crash when multiple `mimalloc v3` copies coexist in one process (`#1327`, fixed in `v3.4.4`). Adopting `v3.7.2` in Rust requires sourcing Microsoft's official upstream **`contrib/rust` crate** directly at `tag = "v3.7.2"` (passing `MI_ENV_PREFIX` via `MIMALLOC_DEFINES`), while benchmarking both read-only and write-heavy workloads to guard against `v3.7.0`-era read regressions ([`microsoft/mimalloc`](https://github.com/microsoft/mimalloc), [Fluree DB `mimalloc` v3 Evaluation](https://labs.flur.ee/docs/db/design/mimalloc-v3-evaluation)).

| Epistemic Tier | Statements Grounded in This Review |
| :------------- | :--------------------------------- |
| **Verified Facts** | Microsoft released `mimalloc v3.7.2` (alongside legacy `v2.5.5` and `v1.15.5`) on Nov 30, 2026, fixing releasing of cached `theap` on thread exit (`#1518`), adding `MI_ENV_PREFIX` across v1/v2/v3, and shipping an official Rust crate in `contrib/rust` usable via `mimalloc = { git = "https://github.com/microsoft/mimalloc", tag = "v3.7.2" }` with C defines passed via `MIMALLOC_DEFINES` ([`microsoft/mimalloc`](https://github.com/microsoft/mimalloc)). Fluree's Nov 2026 evaluation confirmed that `crates.io` `mimalloc` / `libmimalloc-sys` `0.1.49+` switched to `v3` by default, that `0.1.52` bundles `v3.3.2` (affected by the >4 GiB OS-memory fallback fixed in `v3.4.1` and macOS fixed-TLS collision `#1327` fixed in `v3.4.4`), that `v3.5.0`–`v3.7.0` lacked THP hints on direct OS page allocations (`#1502`, fixed in commits `e2a1f17`/`aac4f5f` Nov 18, 2026), and that stripped binaries can be fingerprinted via `page_cross_thread_max_reclaim` (v3+) and `arena_purge_min_size` (v3.6+) ([Fluree DB `mimalloc` v3 Evaluation](https://labs.flur.ee/docs/db/design/mimalloc-v3-evaluation)). |
| **Vendor / Ecosystem Claims** | Fluree's 16-vCPU `m7a.4xlarge` benchmarks reported `v3.7.0` (with `#1502` fix) delivering **+21–28% higher read throughput** under concurrent writes/indexing (p99 write latency dropping from `289–343 ms` on `v2.2.4` to `147–161 ms` on `v3.7.0 + fix`), while regressing **−10% to −19%** on read-only BSBM (Q2 running ~2× slower) relative to `v2.2.4` ([Fluree DB `mimalloc` v3 Evaluation](https://labs.flur.ee/docs/db/design/mimalloc-v3-evaluation)). |
| **Speculation & Open Questions** | Whether upstream `v3.7.2` (Nov 30, 2026) resolved the BSBM Q2 read-only regression observed between `v3.4.5` and `v3.7.0` has not yet been re-measured. When `purpleprotocol/mimalloc_rust` (`crates.io`) will publish a `v3.7.2+` release exposing `MI_ENV_PREFIX` as a Cargo feature remains open. |

## 2. Architecture, Rust Crate Matrix & Thread-Exit Mechanics

### 2.1 Rust Wrapper Crate Availability Matrix (Late 2026)

| Crate / Source | Publisher | Bundled `mimalloc` Version | `MI_ENV_PREFIX` & `#1518` Status | Risk Profile for `id` |
| :------------- | :-------- | :------------------------- | :------------------------------- | :-------------------- |
| **`microsoft/mimalloc` (`contrib/rust`)** | Microsoft (git tag, not on crates.io) | **`v3.7.2`** (added in `v3.6.0`, Oct 17, 2026) | **Supported**: `#1518` fixed; pass `-DMI_ENV_PREFIX=...` via `MIMALLOC_DEFINES` | **Recommended for `v3.7.2` testing**; requires git-tag pin in `Cargo.toml` / Nix `Cargo.lock` |
| **`mimalloc` / `libmimalloc-sys` (crates.io)** | `purpleprotocol` | `0.1.48`: `v2.2.4`; `0.1.49`–`0.1.52`: **`v3.3.2`** default (`v2.3.2` with `v2` feature) | **Missing** (`v3.3.2` predates `#1518`, `#1520`, `#1327`, and `v3.4.1` >4 GiB fix) | **Hazard on caret `0.1`**: silent `cargo update` jumps to buggy `v3.3.2`; pin both `mimalloc = "=0.1.48"` and `libmimalloc-sys = "=0.1.44"` if staying on v2 |
| **`mimalloc3` / `libmimalloc-sys3` (crates.io)** | Third party | `v3.5.0`–`v3.7.0` | Predates `v3.7.2` `#1518`/`#1520` and `#1502` THP fix | Third-party supply-chain dependency; avoid when official `contrib/rust` exists |
| **`mimalloc-safe` (crates.io)** | `napi-rs` | `v2.3.2`–`v2.5.2` (`v2` only) | `v2` line only (no v3 first-class heaps / MTE) | Safe `v2` fallback if `v3` read-only regression affects a service |

### 2.2 Thread-Exit `theap` UAF (`#1518`) & `MI_ENV_PREFIX` Isolation (`#1520`)

- **TLS/FLS Teardown Ordering Hazard**: In Rust binaries embedding C/C++/Zig plugins (or loaded as `cdylib`s into host runtimes), thread-local destructors (`std::thread::LocalKey`, pthread `tls_dtor`, Windows FLS callbacks) run in an unspecified order at thread exit. If `mi_thread_done` tore down a thread's default `theap` before a subsequent Rust `Drop` or logging callback allocated a temporary `String`/`Vec`, pre-`v3.7.2` builds could dereference a freed `theap`. `v3.7.2` (`#1518`) fixes cached `theap` release and routes post-`mi_thread_done` allocations through an on-demand detached `theap` ([`microsoft/mimalloc`](https://github.com/microsoft/mimalloc)).
- **Multi-Instance `MI_ENV_PREFIX` Isolation**: When a host process (e.g., `id` or Python/Node host) and a dynamically loaded native plugin DLL both statically embed `mimalloc`, both copies previously read the same `MIMALLOC_*` environment variables (`MIMALLOC_ALLOW_THP`, `MIMALLOC_PURGE_DELAY`, `MIMALLOC_SHOW_STATS`), causing host tuning to silently alter plugin heaps or produce interleaved diagnostic dumps. Compiling each plugin with a distinct `MI_ENV_PREFIX` (e.g., `ID_PLUGIN_MI_`) cleanly namespaces runtime controls per binary boundary ([`microsoft/mimalloc`](https://github.com/microsoft/mimalloc)).
- **Stripped-Binary Fingerprinting**: Operators auditing release binaries can verify which `mimalloc` generation is linked without debug symbols by scanning strings for `page_cross_thread_max_reclaim` (present in `v3`, absent in `v2`) and `arena_purge_min_size` (present in `v3.6+`, absent in `v3.4.5`/`v3.5`), and running with `<PREFIX>VERBOSE=1` to confirm active options ([Fluree DB `mimalloc` v3 Evaluation](https://labs.flur.ee/docs/db/design/mimalloc-v3-evaluation)).

## 3. Trade-Offs, Failure Modes & Prototype Audit Plan

1. **Exact Pinning Trap on `crates.io`**: Pinning only `mimalloc = "=0.1.48"` is **insufficient** because `0.1.48` allows `libmimalloc-sys >= 0.1.44`, which resolves to `0.1.49+` (`v3.3.2`). Any workspace remaining on `v2` must pin **both** `mimalloc` and `libmimalloc-sys` explicitly ([Fluree DB `mimalloc` v3 Evaluation](https://labs.flur.ee/docs/db/design/mimalloc-v3-evaluation)).
2. **Purge-Delay & THP Defaults Shift (`v2` → `v3.7`)**: `v2.2.4` used `purge_delay=10 ms`, `arena_purge_mult=10` (100 ms effective), whereas `v3.7.0` defaults to `purge_delay=1000 ms`, `arena_purge_mult=4` (4,000 ms effective) and `allow_thp=2` (purging only whole 2 MiB ranges). In Fluree's synthetic fragmented retention probe (424 MiB live), `v3.7.0` retained `3,369 MiB` at default `allow_thp=2` vs. `1,048 MiB` with `MIMALLOC_ALLOW_THP=0` ([Fluree DB `mimalloc` v3 Evaluation](https://labs.flur.ee/docs/db/design/mimalloc-v3-evaluation)).
3. **Workload-Dependent Read Regressions**: Never ship a global allocator bump from a single microbenchmark; run both write-heavy soak tests and read-only query/scan sweeps, checking `MIMALLOC_VERBOSE=1` in CI logs.
4. **Multi-Thread Teardown Stress Test Design**:
   - Spawn 64 short-lived worker threads in a loop (10,000 iterations) where each thread registers a custom `thread_local!` `Drop` guard that allocates/frees 64 B–64 KiB buffers *after* a sibling C/pthread destructor has triggered `mi_thread_done`, plus a dynamically loaded `cdylib` plugin compiled with `MI_ENV_PREFIX=ID_PLUGIN_MI_`.
   - Execute under Linux ASan/TSan (`-Z sanitizer=address` / `thread`) and verify zero UAF, zero deadlock under callback reentrancy (`#1525`), and distinct `VERBOSE=1` startup banners for host vs. plugin.

## 4. Cross-Platform, Wasm & Android Implications

- **Linux & Containers**: `v3.7.2` with `MIMALLOC_ALLOW_THP=0` (or explicit `arena_purge_mult=1`) keeps fragmented container RSS roughly 3× lower than default `allow_thp=2` while preserving v3's cross-thread write-soak gains.
- **macOS**: Upgrading past `v3.4.4` is mandatory if any Rust `cdylib` / Python extension (`PyO3`) embeds `mimalloc v3` inside CPython 3.14+ (`#1327` TLS slot collision fix).
- **Android & Wasm**: `MIMALLOC_ALLOW_THP` defaults off on Android to prevent 2 MiB huge-page bloat on 16 KB page kernels; `v3.7.2` adds ARM64 MTE support and Emscripten/Wasm improvements, while pure `wasm32-unknown-unknown` Rust targets remain on `dlmalloc`/`talc`.

## 5. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id`**: Audit `Cargo.lock` immediately to ensure no crate silently pulled `libmimalloc-sys 0.1.49+` (`v3.3.2`). For `id` plugin DLLs and Rust binaries, evaluate Microsoft's official `contrib/rust` crate pinned to `tag = "v3.7.2"` with `MIMALLOC_DEFINES="MI_ENV_PREFIX=ID_PLUGIN_MI_"` on plugin `cdylib`s, and land the multi-thread TLS/FLS teardown stress test in CI.
- **Roc**: When Roc platforms load native Rust/C host libraries or dynamically loaded plugins, isolate the host's allocator configuration via `MI_ENV_PREFIX` and enforce that memory allocated across the Roc↔host boundary is freed through the owning domain's destructor.
- **Launchpad**: Expose `mimalloc` version fingerprinting (`v2` vs. `v3.6+` via option inspection) and active `MI_ENV_PREFIX` / `allow_thp` settings in Launchpad's runtime diagnostics view.
- **Super**: Add a two-arm benchmark (read-only query/scan sweep + concurrent write/indexing soak + fragmented retention probe) comparing `mimalloc v2.5.5`, `v3.7.2` (default), and `v3.7.2` (`ALLOW_THP=0`) before flipping production defaults.
- **Fleet**: On memory-capped `fleet` edge nodes, tune `MIMALLOC_ALLOW_THP=0` and `MIMALLOC_ARENA_PURGE_MULT=1` when deploying `v3.7.2` so idle fragmented RSS returns to the OS promptly rather than holding 2 MiB ranges.

## 6. Primary Citations

- [`microsoft/mimalloc` Repository (`v3.7.2` Nov 30, 2026: `#1518` `theap` exit fix, `MI_ENV_PREFIX`, official `contrib/rust` crate)](https://github.com/microsoft/mimalloc)
- [Fluree DB — Memory Allocator: `mimalloc` v3 Evaluation (Nov 2026: crate availability matrix, `v3.3.2` >4 GiB & `#1327` bugs, `#1502` THP fix, BSBM/DBLP/soak/retention benchmarks)](https://labs.flur.ee/docs/db/design/mimalloc-v3-evaluation)
