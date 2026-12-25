# `tikv-jemallocator 0.8` (Bundled `jemalloc 5.4.0`, Dec 2026) vs. `rustfs-mimalloc` (V3-Only `mi_free_sized_aligned`) Rust Allocator Audit

- **Catalog Lane:** Languages, Apps & Runtimes (`lane3-b069`)
- **Status:** Living research reference (late-December 2026 audit)
- **Tracking:** `Refs #20785`
- **Scope:** December 2026 Rust global-allocator and `core::alloc::Allocator` audit comparing [tikv/jemallocator](https://github.com/tikv/jemallocator) **`0.8`** (released December 6, 2026, bundling **`jemalloc 5.4.0`**) against [houseme/rustfs-mimalloc](https://github.com/houseme/rustfs-mimalloc) (V3-only bindings to `microsoft/mimalloc v3.7.2` / `v3.7.3-dev`) for `developing-today/code` (`id`, `fleet`, `super`, `atlas`, musl/Nix static builds, and cross-platform services).

## Executive Summary

December 2026 marks a major inflection point in Rust memory-allocator bindings:

1. **`tikv-jemallocator 0.8` (Dec 6, 2026) upgrades bundled jemalloc to `5.4.0` and enables `core::alloc::Allocator` on Rust `1.100+`.** Following jemalloc's April 2026 revival (`5.3.1`, [Discussion #2884](https://github.com/jemalloc/jemalloc/discussions/2884)), `tikv-jemallocator 0.8` bundles **`jemalloc 5.4.0`** (`#185`) with fast paths for `mallocx`/`dallocx`, alignment + custom `jemalloc.quantum` compliance (`#188`), and an optional `alloc_trait` feature implementing `core::alloc::Allocator` on **Rust 1.100+** (baseline MSRV `1.72`) ([tikv/jemallocator Releases](https://github.com/tikv/jemallocator/releases), [CHANGELOG.md](https://github.com/tikv/jemallocator/blob/main/CHANGELOG.md)).
2. **Breaking `malloc_conf` Retirements & `tikv-jemalloc-ctl` Soundness Tightening:** Bundled `jemalloc 5.4.0` **silently ignores seven retired `malloc_conf` settings** (including `tcache_nslots_small_max`) and returns `ENOENT` on their `opt.*` queries. Simultaneously, `tikv-jemalloc-ctl` tightened soundness (`#201`, `#203`): raw `Name`/MIB construction, raw string writes, `ThreadLocal::get`, `prof_reset`, and `stats_print_with_environment` now require `unsafe`, and built-in `name()` accessors return `&CStr`.
3. **V3-Only `mimalloc` Rust Bindings (`rustfs-mimalloc`) Close the Sized-Dealloc & Over-Aligned Gap:** While upstream `microsoft/mimalloc` reached `v3.7.2` on November 30, 2026 ([microsoft/mimalloc](https://github.com/microsoft/mimalloc)), V3-only Rust wrappers like [houseme/rustfs-mimalloc](https://github.com/houseme/rustfs-mimalloc) (pinning `dev3` commit `9284bdd5` / `v3.7.3-dev` atop `v3.7.2`) expose zero-indirection `#[inline(always)]` hot paths, `mi_free_sized_aligned`, `MiMallocExcess`, `malloc_reserve` / `zalloc_reserve` in-place growth, and tiered `MI_SECURE` features (`secure_basic` vs. `secure` = `MI_SECURE=4`), avoiding legacy v1/v2 multi-version bloat.

## December 2026 Rust Allocator Comparison Matrix

| Dimension | `tikv-jemallocator 0.8` (`jemalloc 5.4.0`) | `rustfs-mimalloc` (`mimalloc v3.7.2` / `v3.7.3-dev`) | Operational Implication for `developing-today/code` |
| :--- | :--- | :--- | :--- |
| **Upstream C Engine** | Bundled **`jemalloc 5.4.0`** (Dec 6, 2026 release) | Microsoft **`mimalloc` V3-only** (`v3.7.2` + `dev3` commit `9284bdd5`) | Both engines are actively maintained in late 2026; verify Nix/Cargo lockfiles against retired `malloc_conf` knobs |
| **Rust `Allocator` Trait** | Optional `alloc_trait` implements `core::alloc::Allocator` on **Rust `1.100+`** (MSRV `1.72`) | Implements `GlobalAlloc` + `Allocator` across `MiMalloc`, `MiMallocExcess`, and `&Heap` | Ready for Rust `1.100+` collection-scoped allocators without nightly hacks ([tikv/jemallocator](https://github.com/tikv/jemallocator)) |
| **Hot-Path & Sizing APIs** | Fast paths for `mallocx` and `dallocx`; honors target alignment & custom `jemalloc.quantum` | `#[inline(always)]`, `mi_free_sized_aligned`, `free_csize_aligned` (guarding over-aligned small blocks), `malloc_reserve` / `zalloc_reserve` | `rustfs-mimalloc` avoids over-aligned small-free misrouting; `jemalloc 5.4.0` improves aligned/quantum paths |
| **Introspection & Profiling** | `tikv-jemalloc-ctl` (`unsafe` tightened for raw MIB/writes, `ThreadLocal::get`, `prof_reset`), `thread::tcache_enabled`, `stats::pinned`, experimental profiling hooks (`#172`) | `stats_json_owned()`, `stats_json_into()`, `stats_print_into()` (zero-copy / reusable buffer), `no_profile` feature to strip pprof | `jemalloc` remains the gold standard for live heap profiling (`pprof`/pinned stats); `mimalloc` adds low-overhead JSON stats |
| **Build, Windows & Cross Targets** | Builds bundled C at `-O3` even under Cargo `opt-level = 0` when `debug` feature is off (`#204`/`#205`); removes `paste` dep (`#189`); fixes RISC-V static linking (`#180`), AIX prefixed symbols (`#197`), and Windows `jemalloc_s.lib` + C `bool` ABI (`#202`/`#207`) | Linux, macOS, Windows, ARM, RISC-V, musl; tiered `secure_basic` / `secure` (`MI_SECURE=4`) | Dev builds (`cargo test`) using `tikv-jemallocator 0.8` no longer pay unoptimized C-allocator overhead |

## Deep Technical Audit

### 1. `tikv-jemallocator 0.8` Upgrade Checklist & Gotchas

Upgrading existing Rust services from `tikv-jemallocator 0.6` / `0.7` to **`0.8`** ([Releases](https://github.com/tikv/jemallocator/releases)) introduces four concrete migration items:

- **Audit `MALLOC_CONF` / `_RJEM_MALLOC_CONF` Strings:** Because `jemalloc 5.4.0` silently ignores seven retired settings (including `tcache_nslots_small_max`) and returns `ENOENT` on their `opt.*` mallctl queries, any observability exporter or startup validator querying retired `opt.*` keys will fail with `ENOENT` unless updated.
- **Update `tikv-jemalloc-ctl` Call Sites:** Raw `Name` / MIB construction (`Name::new` now returns `Result`; `Name::mib()` infers length), raw string writes, `ThreadLocal::get`, `prof_reset`, and `stats_print_with_environment` require explicit `unsafe` blocks, and `stats` printing now requires `use_std` + the `stats` feature.
- **Faster Local Debug/Test Runs:** When Cargo selects `opt-level = 0` and the crate's `debug` feature is disabled, `tikv-jemalloc-sys` now compiles bundled `jemalloc 5.4.0` at `-O3` and strips C debug info on GCC/Clang (`CFLAGS` still overrides) (`#204`, `#205`).
- **Cleaner Dependency Graph & Windows Parity:** Removing the `paste` proc-macro dependency (`#189`) trims compile times, while Windows builds now match jemalloc's C `bool` ABI (`#202`) and link `jemalloc_s.lib` directly with the `_rjem_` prefix preserved (`#207`).

### 2. `rustfs-mimalloc` & `mimalloc v3.7.2` Architectural Trade-Offs

For latency-sensitive, musl-linked, or security-hardened Rust binaries where heap profiling is secondary to throughput and low RSS:

- **Thread-Heap (`theap`) Teardown Safety:** `mimalloc v3.7.2` (Nov 30, 2026) fixed cached `theap` release and default-`theap` use-after-free on thread exit (`#1518`) plus heap-stat merging races (`#1524`) ([microsoft/mimalloc](https://github.com/microsoft/mimalloc)). `rustfs-mimalloc` pins post-`v3.7.2` `dev3` (`9284bdd5`) for additional teardown and no-heap-context collection fixes ([houseme/rustfs-mimalloc](https://github.com/houseme/rustfs-mimalloc)).
- **Tiered Hardening:** Unlike jemalloc's performance-first default, `mimalloc v3.7.x` offers selectable hardening tiers (`MINIMAL` ~1% overhead metadata guard pages, `BASIC` free-list encoding + double-free checks, and full `MI_SECURE=4` with randomized free lists and delayed reuse).
- **Caveat on Unreleased C Snapshots:** Production `developing-today/code` services should prefer tagged `v3.7.2` sources (or verify upstream SHA-256 provenance) rather than unversioned `dev3` snapshots unless a specific teardown fix is required.

## Concrete Relevance to `developing-today/code`

1. **Server & Daemon Tier (`fleet`, `super`, `atlas`):** Upgrading `tikv-jemallocator` to `0.8` gives Linux/musl daemons `jemalloc 5.4.0` fast paths, `-O3` allocator builds in `cargo test`, `stats::pinned` / `thread::tcache_enabled` controls, and Rust `1.100+` `core::alloc::Allocator` readiness—provided all `MALLOC_CONF` strings and `tikv-jemalloc-ctl` `opt.*` queries are audited against the 7 retired keys.
2. **Hardened / Short-Lived Edge & CLI Binaries (`id`, `launchpad`, Nix musl builds):** `mimalloc v3.7.2` (with `MI_SECURE=MINIMAL` or `BASIC` and `MI_ENV_PREFIX` isolation) remains attractive where low RSS, musl static linking, and metadata guard pages outweigh jemalloc's `pprof` heap-profiling ecosystem.
3. **Android 16 KB Page-Size Gate:** Continue pairing any non-system Android allocator choice with the pre-Feb-2027 16 KB page-size and zram audit (see sibling Android NDK entry below).

## Related Research Catalog Entries

- [`mimalloc v3.7.2` (Nov 2026): `theap` Exit Fixes, `MI_ENV_PREFIX` & Swift/C23 ABI Refresh](./mimalloc-v372-nov-2026-theap-exit-fixes-mi-env-prefix-and-swift-c23-abi-2026-refresh.md)
- [Rust Allocators (2026): Meta Unarchives `jemalloc`, `mimalloc v3`, `pprof`, `dhat` & musl/glibc RSS Trade-Offs](./rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md)
- [Rust Global Allocator Benchmark: `mimalloc v3` vs. `jemalloc` for `id` & `fleet`](./rust-global-allocator-benchmark-mimalloc-v3-vs-jemalloc-for-id-and-fleet.md)
- [`snmalloc` 0.7.0–0.7.6 & `snmalloc-rs`: Message-Passing Allocator, PAC Hardening, GWP-ASan & vs. `mimalloc`/`jemalloc` (2026)](./snmalloc-070-to-076-and-snmalloc-rs-2025-2026-message-passing-allocator-pac-hardening-gwp-asan-and-vs-mimalloc-jemalloc-2026.md)
- [Rust musl Static Linking, `mimalloc` Allocator & `cargo-auditable` Supply-Chain Builds (2026)](./rust-musl-static-linking-mimalloc-allocator-and-cargo-auditable-supply-chain-builds-2026.md)
