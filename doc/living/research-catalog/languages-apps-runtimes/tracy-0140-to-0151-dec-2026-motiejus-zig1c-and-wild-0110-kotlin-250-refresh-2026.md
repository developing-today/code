# Tracy Profiler `v0.14.0`–`v0.15.1` (Dec 2026), `motiejus/zig1.c` Zig `0.17.1` Bootstrap Shortcut, and Wild `v0.11.0` / Kotlin `2.5.0` Refresh

**Date:** 2027-01-01
**Lane:** Research Library Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
**Refs:** #20785
**Batch:** `research-library-lane3-b223-v1`
**Status:** Producer-complete, statically audited (`compiled_by_producer: false`)

## Scope & Context

This entry refreshes our performance-engineering track past [Tracy `0.13.1`](./tracy-0131-and-rust-tracy-client-tracing-tracy-feature-flags-security-boundaries-vs-perfetto-and-samply-2026.md) by covering **Tracy `v0.14.0` through `v0.15.1` (Dec 18, 2026)**, resolves the `b222`-queued **`motiejus/zig1.c`** Zig `0.17.1` bootstrap interpreter, and records concise late-2026 anchors for **Wild linker `v0.11.0`** ([prior Wild audit](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)) and the **Kotlin `2.5.0` / KSP `2.3.16` / AGP `9.5.3`–`9.6.0-rc`** compatibility matrix ([prior AGP 9.5–9.6 audit](./agp-95-to-96-and-gradle-993-to-994-dec-2026-kgp-250-split-ksp-decoupling-on-device-coverage-markdown-reports-and-memory-budgets-for-id-android-2026.md)).

## 1. Tracy Profiler `v0.14.0` – `v0.15.1` (Aug – Dec 18, 2026)

All release details below are verified directly from [`wolfpld/tracy/NEWS`](https://github.com/wolfpld/tracy/blob/master/NEWS) (BSD-3-Clause, [Context7 metadata](https://context7.com/wolfpld/tracy)).

### `v0.15.1` (Dec 18, 2026)

- **ARM64 Windows:** Added ARM64 Windows CI builds including official release binaries.
- **GPU Zone Comparison:** The trace-compare window can now display and compare **GPU zones** side by side.
- **Tracy Assist Simplification:** Requires only a single chat model; the separate embeddings model and `"learn manual"` step for semantic manual search were removed.
- **Fixes & Hardening:** Fixed zero key-repeat-rate handling on Wayland, fixed `vkResetQueryPool` discovery on **Vulkan 1.0 and 1.1**, improved function-name shortening edge cases, and landed hardening fixes.

### `v0.15.0` (Nov 5, 2026)

- **API Break:** Lock-related `AfterUnlock` instrumentation methods were renamed to `BeforeUnlock`.
- **New `monitor` Utility (Linux):** Launches or attaches to an **uninstrumented** Linux process and performs sampling call-stack profiling — narrowing the overlap with [samply](./samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md) and [simpleperf](./android-simpleperf-profcollectd-and-coresight-etm-autofdo-2025-2026-trbe-branch-list-bolt-rustc-1100-profile-sample-use-and-samply-workflows-for-id-android-2026.md).
- **Android Exit-Crash Fix:** Fixed a **use-after-free crash** during program exit when the profiler resolved symbols after static objects had already been destroyed on Android.
- **Web & Automation:** Added web-hosted trace loading in the web demo, a C API for sections, frame/per-section exports in `cvsexport` (`-F` / `-S`), CJK typography rendering, plot filtering + optional tree hierarchy, and improved Apple system info reporting.

### `v0.14.0` (Aug 9, 2026) & `v0.14.1` (Aug 22, 2026)

- **API Break (`v0.14.0`):** Removed `Secure` variants of memory alloc/free macros because the secure code path is now **always enabled** (`TracySecureAlloc(...)` -> `TracyAlloc(...)`).
- **WebGPU & Utilities:** Added **WebGPU** profiling support, the **`tracy-merge`** utility for combining trace files, Windows on ARM64 with MSVC, official macOS (manual quarantine handling) and Linux AppImage (Ubuntu 24.04 base, Wayland-required) binaries, extended CUDA memory tracking, and `TracyLogString` source/severity metadata.
- **`v0.14.1`:** Dropped loading support for pre-`0.11` traces and hardened string-length encoding in the wire protocol.

### Failure Modes & Operational Notes

- **No cross-version wire guarantee:** Tracy explicitly warns that mismatched client/server versions are not guaranteed to interoperate and network-protocol breakages are not enumerated in release notes. Pin client and GUI versions together in Nix/CI.
- **Macro Migration:** Codebases upgrading from `0.13.x` must replace `TracySecureAlloc` / `TracySecureFree` macros and rename `AfterUnlock` hooks to `BeforeUnlock`.

## 2. `motiejus/zig1.c` — Zig `0.17.1` C-Based Bootstrap Interpreter (Dec 2026)

From the author's Dec 9–10, 2026 report on [Ziggit](https://ziggit.dev/t/whats-everybody-working-on-december-edition/18660?page=2) (author-reported, LLM-assisted):

- **What It Is:** A **~120 kLoC** C implementation of a Zig `0.17.1` interpreter specifically engineered to compile with **`tcc`** (Tiny C Compiler), started manually and finished with LLM assistance.
- **Measured Trade-Off (Author-Reported):** On the author's desktop, generating `zig2` via `zig1.c` takes **5–6 hours** — roughly the **same wall-clock time** as bootstrapping through the full official C++ stage1 chain.
- **Maintenance & Trust Caveat:** The author explicitly states they are **not promising to maintain `zig1.c`**, calling it a **one-off shortcut** in dependency count rather than wall time or LOC surface area. Future upgrades (`0.17 -> 0.18+`) should use Zig's official `zig1.wasm` bootstrap chain.
- **Relevance to Nix / `developing-today`:** Do **not** replace our reproducible Nix/Zig bootstrap with `zig1.c`; treat it solely as an informative supply-chain/bootstrapping experiment demonstrating why `zig1.wasm` remains the cleaner auditable anchor.

## 3. Wild Linker `v0.11.0` & Kotlin `2.5.0` Compatibility Anchors

- **Wild Linker `v0.11.0` (Oct 23–24, 2026; [releases](https://github.com/wild-linker/wild/releases/), [repo](https://github.com/wild-linker/wild), [XERJ Dec 26, 2026 snapshot](https://xerj.org/rust/wild-linker-rust-fast-builds)):** Apache-2.0 (`4,188` stars, `167` forks as of Dec 26, 2026). Key `v0.11.0` changes: **Wasm feature enabled by default** (debug info not yet supported), GNU linker scripts advanced enough for Linux kernel modules, macOS self-linking (not yet default), proper ELF COMDAT support, and a **default 32-thread cap** to avoid Linux per-inode mutex contention. Compare against [Mold `3.1.0`](./mold-310-dec-2026-rust-linker-macos-windows-beta-compact-debug-arm64-bti-pac-gcs-mimalloc-372-and-vs-wild-lld-for-developing-today-2026.md) when benchmarking `developing-today/code` dev links.
- **Kotlin `2.5.0` / KSP `2.3.16` / AGP `9.5.3` (Dec 2026; [Kotlin releases](https://kotlinlang.org/docs/releases.html), [AppMama matrix](https://appmama.app/blog/update-kotlin-version-android-studio)):** Kotlin `2.5.0` (Dec 2, 2026) ships **Stable Kotlin/Wasm**. Compatible Android stack as of Dec 25, 2026: **KSP `2.3.16`** (Dec 16, 2026) and **AGP `9.5.3`** (Nov 25, 2026; `9.6.0` at RC), with Compose `1.13` (Nov 2026) requiring Kotlin `>= 2.2` and `compileSdk 37` / AGP `>= 9.2` since Compose `1.12`. Note `android { kotlinOptions {} }` is removed in AGP 9 in favor of `kotlin { compilerOptions {} }`, and `kapt` is unsupported with built-in Kotlin.

## 4. Concrete Relevance & Actionable Ideas

- **`id` Android & Cross-Platform Profiling:** Upgrade any Tracy instrumentation in `id`/Rust/Zig native libraries to **`v0.15.1`** to pick up the **Android exit symbol-resolution UAF fix**, **WebGPU profiling**, and **GPU-zone diffing** in trace compare. Evaluate Tracy `0.15.0`'s Linux `monitor` utility for quick uninstrumented sampling checks alongside `samply`.
- **CI Build Matrix Hygiene:** Pin `tracy` client and capture/GUI binaries to the same exact minor version (`0.15.1`); benchmark **Wild `v0.11.0`** (`--threads` capped at `32`) against Mold `3.1.0` on our Rust/Wasm workspaces; keep **`id` Android** pinned to a verified `Kotlin 2.5.0` + `KSP 2.3.16` + `AGP 9.5.3` tuple when migrating off AGP 9.4.
- **Bootstrapping Policy:** Keep Nix/Zig pinned to official `zig1.wasm` bootstrap paths rather than `motiejus/zig1.c`.

## 5. Newly Queued Follow-Ups

1. **`tracy-merge` & `cvsexport -F/-S` CI regression harness:** Prototype automated frame/section CSV diffing for `id` and `ROC Arcade` headless benchmarks.
2. **Wild `v0.11.0` `--features llvm-lto` startup cost:** Measure the documented `~10ms` LLVM dynamic-link startup overhead on `wasm32` targets against `rust-lld` and `mold 3.1.0`.
3. **Cross-lane note (Ziggit Dec 2026):** `lalinsky/nats.zig` was referenced in the Dec 2026 Ziggit thread powering edge sync — pointer for Lane 2.

## 6. Sources

- Tracy Profiler NEWS (`v0.14.0` – `v0.15.1`, Dec 18, 2026): https://github.com/wolfpld/tracy/blob/master/NEWS
- Tracy Profiler license/metadata: https://context7.com/wolfpld/tracy
- Ziggit December 2026 edition (`motiejus/zig1.c`, Dec 9–10, 2026): https://ziggit.dev/t/whats-everybody-working-on-december-edition/18660?page=2
- Wild Linker repository & `v0.11.0` releases: https://github.com/wild-linker/wild and https://github.com/wild-linker/wild/releases/
- XERJ Wild `0.11.0` metrics snapshot (Dec 26, 2026): https://xerj.org/rust/wild-linker-rust-fast-builds
- Kotlin releases (`2.5.0`, Dec 2, 2026): https://kotlinlang.org/docs/releases.html
- AppMama Kotlin `2.5.0` / KSP `2.3.16` / AGP `9.5.3` compatibility matrix: https://appmama.app/blog/update-kotlin-version-android-studio
- Cross-linked catalog entries:
  - [tracy-0131-and-rust-tracy-client-tracing-tracy-feature-flags-security-boundaries-vs-perfetto-and-samply-2026.md](./tracy-0131-and-rust-tracy-client-tracing-tracy-feature-flags-security-boundaries-vs-perfetto-and-samply-2026.md)
  - [samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md](./samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md)
  - [android-simpleperf-profcollectd-and-coresight-etm-autofdo-2025-2026-trbe-branch-list-bolt-rustc-1100-profile-sample-use-and-samply-workflows-for-id-android-2026.md](./android-simpleperf-profcollectd-and-coresight-etm-autofdo-2025-2026-trbe-branch-list-bolt-rustc-1100-profile-sample-use-and-samply-workflows-for-id-android-2026.md)
  - [wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)
  - [mold-310-dec-2026-rust-linker-macos-windows-beta-compact-debug-arm64-bti-pac-gcs-mimalloc-372-and-vs-wild-lld-for-developing-today-2026.md](./mold-310-dec-2026-rust-linker-macos-windows-beta-compact-debug-arm64-bti-pac-gcs-mimalloc-372-and-vs-wild-lld-for-developing-today-2026.md)
  - [agp-95-to-96-and-gradle-993-to-994-dec-2026-kgp-250-split-ksp-decoupling-on-device-coverage-markdown-reports-and-memory-budgets-for-id-android-2026.md](./agp-95-to-96-and-gradle-993-to-994-dec-2026-kgp-250-split-ksp-decoupling-on-device-coverage-markdown-reports-and-memory-budgets-for-id-android-2026.md)
