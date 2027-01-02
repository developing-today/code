# `cargo-pgo` & BOLT Release Pipeline with `gungraun` Gates for `id` & `fleet`

- **Revision**: `r2` (deep research & release-engineering blueprint)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b046`)
- **Date**: 2026-12-28
- **Next Refresh**: 2027-06-28
- **Tracking**: `Refs #20785`

## 1. Core Question & Release-Engineering Verdict

How can `developing-today/code` capture **5–20% PGO + 5–10% BOLT runtime speedups** on CPU-intensive Rust release binaries (`id`, `fleet`) without slowing down PR CI, blowing up runner disk quotas, or overfitting binaries to synthetic micro-benchmarks?

**Engineering Verdict**:

- **Never run PGO or BOLT on PR CI**. Keep PR loops fast (`--profile dev` / Cranelift / Thin LTO) and reserve **`cargo-pgo` + optional Linux LLVM BOLT** strictly for **tagged release and nightly performance pipelines**.
- **Drive profiles from a versioned, deterministic replay corpus** (real `id` reconcile/sync traces and `fleet` routing/proxy fixtures—never unit-test suites) and merge per-process `.profraw` data safely using `%m`/`%p` hygiene to avoid both profile clobbering and multi-GB disk explosions.
- **Gate every optimized artifact with `gungraun` (`0.18`–`0.19`)** on Linux CI using Valgrind Callgrind (deterministic instruction/cache counts) and/or Linux `perf` hardware counters so a mis-trained profile that regresses hot paths fails release promotion automatically before artifacts are signed and published.

## 2. History, Tooling Architecture & 2025–2026 Evolution

- **`cargo-pgo` (Kobzol)**: Automates LLVM's multi-step Feedback-Directed Optimization (FDO) workflow for Cargo workspaces. Under the hood, `cargo pgo` wraps `cargo` invocations, forces `--release` and an explicit `--target` triple (so Cargo proc-macros and `build.rs` build scripts are **not** instrumented), passes `-Cprofile-generate=<dir>` during instrumentation, merges `.profraw` files via `llvm-profdata` (from `rustup component add llvm-tools-preview`), and recompiles with `-Cprofile-use=<merged.profdata>`.
- **LLVM BOLT (Binary Optimization and Layout Tool)**: Operates **after linking** on compiled ELF binaries (`llvm-bolt` + `merge-fdata`), reordering hot basic blocks and functions at the machine-code level to minimize instruction-cache (i-cache) misses, iTLB pressure, and taken-branch mispredictions. Because `rustc` does not invoke BOLT natively, `cargo-pgo` emits separate `<binary>-bolt-instrumented` and `<binary>-bolt-optimized` artifacts on Linux.
- **`gungraun` (successor to `iai-callgrind`, `0.18`–`0.19`)**: Renamed from `iai-callgrind` (Old Norse _Gungnir_ + _raun_, "one-shot test"), `gungraun` replaces Rust's default `cargo bench` harness with deterministic one-shot Valgrind (**Callgrind**, **Cachegrind**, **DHAT**) and **Linux `perf`** measurement for both library and **binary benchmarks**—including async, multi-threaded, and multi-process Rust executables. Unlike wall-clock harnesses (Criterion/Divan), Callgrind instruction counts remain noise-free even on shared, noisy GitHub Actions / homelab CI runners.

## 3. End-to-End Two-Stage Release Pipeline & State Model

| Stage                        | Command / Tooling                                         | Artifact / Output          | Runner Scope               | Primary Metric / Gate                          |
| :--------------------------- | :-------------------------------------------------------- | :------------------------- | :------------------------- | :--------------------------------------------- |
| **0. Baseline Build**        | `cargo build --release --target <triple>` (Thin/Fat LTO)  | Baseline release binary    | Tagged release / nightly   | `gungraun` Callgrind + `perf` baseline         |
| **1. PGO Instrument**        | `cargo pgo build -- --bin <name>` (`-Cprofile-generate`)  | Instrumented binary        | Linux / macOS / Windows    | Deterministic replay corpus execution          |
| **2. Profile Merge & PGO**   | `cargo pgo optimize -- --bin <name>` (`llvm-profdata`)    | PGO-optimized binary       | Linux / macOS / Windows    | Verify zero missing-profile warnings           |
| **3. BOLT Instrument (Opt)** | `cargo pgo bolt build -- --bin <name>` (`--emit-relocs`)  | `<bin>-bolt-instrumented`  | Linux `x86_64` / `aarch64` | Replay corpus -> `.fdata` profiles             |
| **4. BOLT Optimize (Opt)**   | `cargo pgo bolt optimize -- --bin <name>` (`llvm-bolt`)   | `<bin>-bolt-optimized`     | Linux `x86_64` / `aarch64` | Relocations intact; binary runs cleanly        |
| **5. Regression Gate**       | `cargo bench --bench <gungraun_bin>` (Callgrind + `perf`) | Instruction & cycle deltas | Linux CI gate              | Fail release if PGO/BOLT regresses > threshold |

### Key Mechanics & Interaction Between PGO, LTO, BOLT & `gungraun`

1. **Why PGO + BOLT Stack**: Compiler-level PGO (`-Cprofile-use`) informs LLVM's middle-end and backend about **inlining thresholds, hot/cold function splitting, register allocation, and branch probabilities** across translation units (especially potent when combined with Thin or Fat LTO). Post-link BOLT sees the **final linked binary** (including static C/Rust dependencies and cross-crate layout) and re-packs hot basic blocks contiguously in `.text`, recovering an additional 5–10% on large binaries with heavy instruction-cache footprints.
2. **Why `gungraun` Needs Both Callgrind and Linux `perf` for BOLT**:
   - **Important measurement caveat**: Valgrind Callgrind simulates an idealized cache/instruction model and excels at detecting **instruction-count regressions** from PGO inlining/codegen decisions on noisy CI VMs. However, Callgrind's estimated cycles only _correlate_ with real hardware wall-clock speed and cannot capture real CPU front-end microarchitectural effects (decoded uop cache, hardware branch predictor, real iTLB) that BOLT specifically targets.
   - Therefore, pair **`gungraun` Callgrind** (deterministic instruction/L1i/LL cache gate on any Linux runner) with **`gungraun` Linux `perf`** (real hardware cycles, branch-misses, and `L1-icache-load-misses` on dedicated bare-metal homelab runners) to validate BOLT's machine-layout wins honestly.

## 4. Failure Modes, Pitfalls & CI Hygiene

1. **Unrepresentative Training Workload (Performance Regression)**:
   - As `cargo-pgo` explicitly warns, PGO and BOLT optimize strictly for the profiled paths; running a binary on workloads that diverge substantially from its training trace can make real-world latency **slower** than plain `--release`.
   - **Mitigation**: Maintain a curated, version-controlled `bench-corpus/` in `developing-today/code` exercising realistic `id` CRDT sync/reconcile graphs, SQLite queries, and `fleet` HTTP/RPC routing distributions—not synthetic unit tests.
2. **Multi-Process `.profraw` Clobbering & Disk Explosion**:
   - By default, concurrent child processes overwrite the same `.profraw` file. Adding `%p` to `LLVM_PROFILE_FILE` isolates per-process files, but fork-heavy workloads can explode disk usage (historically tens of MB for a single profile vs. nearly **60 GiB** for unbounded per-process profiles).
   - **Mitigation**: Use `LLVM_PROFILE_FILE="default_%m_%4p.profraw"` (merging into a fixed pool of 4–8 files per binary signature `%m`) or run `llvm-profdata merge` incrementally between corpus shards and delete raw `.profraw` files immediately.
3. **3–4x Build-Time Multiplication**:
   - Full Fat LTO + PGO + BOLT compiles the release graph twice plus a link/BOLT pass, multiplying wall-clock build time by 3–4x.
   - **Mitigation**: Gate PGO+BOLT strictly behind a Nix flake release output (e.g., `nix build .#id-pgo-bolt`) or tagged GitHub Release matrix; never run on PR merges.
4. **Cross-Compilation & Platform Asymmetric Support**:
   - **PGO** works across Linux, macOS, and Windows (provided `llvm-tools-preview` supplies `llvm-profdata`), but **collecting profiles requires executing the instrumented binary on the target OS/architecture** (no cross-running an `aarch64-linux` binary on `x86_64` without QEMU, whose skewed timing/overhead only affects sampling—instrumentation counts remain valid, though native execution is strongly preferred).
   - **BOLT** is primarily a Linux ELF tool (`x86_64` / `aarch64`, requiring `-Clink-arg=-Wl,--emit-relocs` and `llvm-bolt`/`merge-fdata`, often packaged via Nix or Docker).
   - **`gungraun`** requires Valgrind or Linux `perf` and **cannot run on Windows** or platforms lacking both (macOS Valgrind support is historically fragile; run `gungraun` gates on Linux CI/homelab runners).
5. **ARM64 BTI & Android 16 KB ELF Constraints**:
   - On `aarch64` Linux/Android targets with Branch Target Identification (BTI) or Android's mandatory 16 KB ELF page-alignment (`-z max-page-size=16384`), post-link binary rewriting via BOLT must be audited carefully so segment alignments and BTI landing pads are preserved; default to **PGO-only (no BOLT)** for Android `.so` JNI artifacts until validated on-device.

## 5. Benchmarks, Performance & Cross-Platform / Wasm / Android Implications

- **Expected Speedup Envelope (Literature & Upstream Reports)**:
  - **PGO alone**: Typically **5–20%** runtime speedup on branch-heavy, polymorphic, or large-codebase Rust binaries (compilers, databases, proxies, sync engines).
  - **BOLT on top of PGO**: Typically **5–10%** additional speedup (up to ~15% on large instruction-footprint server binaries).
- **Wasm (`wasm32-unknown-unknown` / `wasm32-wasip2`)**:
  - Neither `cargo-pgo` native `.profraw` instrumentation nor ELF `llvm-bolt` applies to WebAssembly modules. For Wasm release size and speed in `id` web builds and ROC Arcade, use **`wasm-opt` (`Binaryen`)** (`-O3`/`-Oz`) and Wasmtime AOT (`.cwasm`) instead.
- **Android (`aarch64-linux-android`)**:
  - Native Rust libraries (`libid_jni.so`) can theoretically consume PGO profiles gathered from on-device instrumented runs (or representative Linux `aarch64` core-library workloads if ABI-matched), while Kotlin/DEX startup uses **ART Baseline/Startup Profiles + R8 full mode**. Skip BOLT on Android `.so` artifacts to avoid breaking 16 KB `PT_LOAD` alignment or NDK symbolication.

## 6. Epistemic Classification: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `cargo-pgo` wraps `cargo --release --target <triple>`, uses `llvm-profdata` (`rustup component add llvm-tools-preview`) for PGO, and wraps `llvm-bolt` + `merge-fdata` to produce separate `<bin>-bolt-instrumented` and `<bin>-bolt-optimized` binaries.
  - `cargo-pgo` documentation explicitly states that BOLT and Docker support are experimental and that unrepresentative training workloads can degrade binary performance.
  - `gungraun` (successor to `iai-callgrind`) integrates Valgrind (Callgrind, Cachegrind, DHAT) and Linux `perf` into `cargo bench` for both library and binary benchmarks (including async, multi-threaded, and multi-process targets), and does not support Windows.
  - `gungraun` documentation explicitly states that Callgrind cycle estimates are relative comparison metrics (not wall-clock replacements) and recommends Linux `perf` for real hardware cycles.
- **Vendor / Community Claims** (external workload averages, unmeasured on `id`/`fleet` yet):
  - Typical 5–20% PGO and 5–10% (up to ~15%) BOLT runtime gains across production Rust binaries (reported in `rustc`, OxidizeConf 2025, and Rust CI case studies).
  - Up to ~60 GiB per-process `.profraw` disk growth on fork-heavy `rustc` builds when `%p` is unbounded.
- **Speculation / Open Questions**:
  - Exact net speedup of PGO + BOLT on `id` sync/reconcile loops and `fleet` Pingora/axum proxies has not yet been measured in `developing-today/code`; I/O-bound paths may see < 3% end-to-end gain, in which case PGO-only (without BOLT's Linux packaging complexity) may be the better maintenance trade-off.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`id`**: Prime candidate for **tagged-release PGO** (`cargo pgo build` -> deterministic `id-sync` + SQLite reconcile replay corpus -> `cargo pgo optimize`) on Linux/macOS/Windows desktop/CLI binaries, gated by `gungraun` binary benchmarks on Linux CI. Defer BOLT until `id` binary `.text` size justifies i-cache layout optimization.
- **`Fleet`**: Highest-ROI target for **full PGO + Linux BOLT** (`x86_64` and `aarch64` Talos containers) because long-running `fleet` proxies, authz evaluators, and sync daemons have large instruction footprints where BOLT's basic-block packing directly reduces i-cache misses under sustained RPS. Gate with `gungraun` Linux `perf` on bare-metal homelab runners.
- **`Roc`**: Compiler/CLI toolchains (`roc` build/check drivers) behave like `rustc`—classic 10–20% PGO + 5–10% BOLT beneficiaries—whereas generated ROC Arcade Wasm games rely on `wasm-opt` instead.
- **`Launchpad` & `Super`**: Apply PGO+BOLT only to long-lived Rust control-plane binaries or self-hosted `super` workers; Cloudflare Workers (Wasm/JS) bypass `cargo-pgo`/BOLT entirely.

## 8. Related Research & Primary Citations

### Related Catalog Articles

- Primary deep dive: [`cargo-pgo` & LLVM BOLT for Rust (2025–2026)](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md)
- Companion perf gates: [`gungraun` (`0.18`–`0.19`) Deterministic CI Regression Gates](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)
- Companion compiler doc: [`rustc` 2026 Speedups & Cross-LTO](./rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026.md)
- Companion BOLT ARM64 audit: [BOLT, BRAY Tracing & ARM64 BTI Release Audit for `fleet`](./bolt-bray-tracing-and-arm64-bti-release-audit-for-fleet-starter.md)

### Primary External Citations

1. [`Kobzol/cargo-pgo` — Official GitHub Repository & PGO/BOLT Workflow Documentation](https://github.com/kobzol/cargo-pgo)
2. [Jakub Beránek (Kobzol) — Optimizing Rust Programs with PGO and BOLT Using `cargo-pgo`](https://kobzol.github.io/rust/cargo/2023/07/28/rust-cargo-pgo.html)
3. [`gungraun/gungraun` — High-Precision, One-Shot Benchmarking Harness for Rust (Valgrind & Linux `perf`)](https://github.com/gungraun/gungraun)
4. [OxidizeConf — The Basics of Profile-Guided Optimization (PGO) in Rust (Aug 17, 2025)](https://jonathan-lalou.sayasoft.fr/2025/08/17/oxidizeconf2024-the-basics-of-profile-guided-optimization-pgo-in-rust/)
5. [Medium Engineering — LTO, PGO & LLVM BOLT Trade-Offs in Rust CI (Jan 21, 2026)](https://medium.com/@trivajay259/the-lto-evangelist-what-a-single-github-user-taught-me-about-optimization-community-and-073eee32c68b)

## Living Roc Host ABI Cross-Reference

Optimized `id` and `fleet` Rust host binaries benchmarked under Cargo PGO, BOLT, and Gungraun gates expose and enforce the living Roc host ABI contracts under `pkgs/id/` audited at `40a4b5a5469e`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
