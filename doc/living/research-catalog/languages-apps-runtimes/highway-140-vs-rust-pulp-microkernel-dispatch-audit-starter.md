# Google Highway `1.4.0` vs. Rust `pulp` (`0.22.3`): Microkernel SIMD Dispatch & FFI Boundary Audit

- **Slug**: `highway-140-vs-rust-pulp-microkernel-dispatch-audit-starter`
- **Category**: SIMD Dispatch & FFI Boundaries
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-06-27`
- **Related Items**:
  - [Google Highway 1.4.0 (SVE/i8mm, AVX10.2, RVV & NUMA Topology) vs. Rust `pulp` (Late 2026 Refresh)](./google-highway-140-sve-i8mm-avx102-numa-topology-and-rust-pulp-2026.md)
  - [`abi-cafe` & `libabigail` Cross-Compiler C-ABI Verification for Rust, Zig & Roc](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
  - [Crane `0.21`–`0.24.0` Nix Incremental Rust Builds & R2 Cache](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md)
  - [CubeCL `0.11`–`0.12` Multi-Backend Compute vs. `faer` & OpenBLAS](./cubecl-011-to-012-and-cubek-2025-2026-rust-2024-multi-backend-gpu-compute-jit-pliron-ir-wgpu-cuda-metal-cpu-simd-and-nix-tradeoffs-vs-faer-and-openblas-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

This audit establishes the concrete engineering boundary for `developing-today/code` between staying **pure-Rust with `pulp`** (`v0.22.3`, MIT, created for `faer-rs`) versus crossing a C-ABI boundary into **Google Highway `1.4.0`** (released April 22–23, 2026, dual Apache-2.0 / BSD-3-Clause) ([sarah-quinones/pulp](https://github.com/sarah-quinones/pulp), [pulp on crates.io](https://crates.io/crates/pulp), [google/highway Releases](https://github.com/google/highway/releases)). Both libraries solve runtime SIMD dispatch from a single generic kernel, but they optimize for opposite integration boundaries: `pulp` preserves **zero-C++ hermetic Cargo/Nix/Wasm builds**, whereas Highway `1.4.0` delivers **scalable-vector ISAs (`SVE`/`SVE2`, `RVV`), AI quantization ops (`i8mm`, `dpbf16`, `AVX10.2`), NUMA topology discovery, and `VQSort`** at the cost of a C++ toolchain and FFI boundary.

**Decision Policy**: Default all Rust crates in `id`, `fleet`, `super`, and `launchpad` to **`pulp`** (or `faer` for linear algebra). Introduce a thin, versioned C-ABI wrapper around **Highway `1.4.0`** _only_ when an end-to-end profile demonstrates a **>2× hot-path speedup** on an ISA or algorithm `pulp` cannot express (specifically `VQSort`, ARM `i8mm`/`SVE2`, x86 `AVX10.2`, or RISC-V `RVV`) and the kernel executes coarse-grained work that amortizes FFI call overhead.

## 2. Architecture & Dispatch Mechanics

### 2.1 Pure-Rust `pulp` (`Arch::new()` + `WithSimd`)

`pulp` exposes a safe Rust trait abstraction (`Simd`, `WithSimd`, and the `#[pulp::with_simd]` proc-macro) backed by `Arch::new()`, which detects CPU features at runtime and dispatches to monomorphized target-feature functions compiled into the same Rust binary ([sarah-quinones/pulp](https://github.com/sarah-quinones/pulp), [pulp docs.rs](https://docs.rs/pulp/latest/aarch64-apple-darwin/pulp/)). It supports both **autovectorization** (`arch.dispatch(|| { ... })`) and **explicit manual vectorization** (`simd.splat_f64s`, `simd.mul_f64s`, explicit head/tail slice splitting) across x86-64 (emulated 128/256/512-bit lanes + AVX2/AVX-512), AArch64 (`NEON`), and `wasm32` SIMD (`pulp-wasm-simd-flag`) ([sarah-quinones/pulp](https://github.com/sarah-quinones/pulp)).

### 2.2 C++ Google Highway `1.4.0` (`HWY_DYNAMIC_DISPATCH` & `contrib/`)

Google Highway achieves **length-agnostic** SIMD in C++ by re-including a target header (`foreach_target.h`) once per enabled ISA and routing calls through a cached function-pointer table (`HWY_DYNAMIC_DISPATCH`). Release `1.4.0` extends this model well beyond basic vector arithmetic ([google/highway Releases](https://github.com/google/highway/releases)):

- **ISA Breadth**: Re-enabled ARM **SVE**, added **`i8mm`** for SVE/`NEON_BF16`, **`AVX10.2`** float-to-int conversions, `dpbf16` `WidenMulPairwiseAdd`, `SumOfMulQuadAccumulate`, `RVV` superoptimizer-tuned ops and runtime-dispatch groundwork, plus POWER, s390x, and `WASM_EMU256` ([google/highway Releases](https://github.com/google/highway/releases), [google/highway](https://github.com/google/highway)).
- **Compute Primitives**: `hwy/contrib/sort` (**`VQSort`** vectorized quicksort + `VQSelect`/`HeapSelect`), `hwy/contrib/topology` (NUMA node detection on Linux/Windows/Apple), autotuned `ThreadPool` (avoiding `WakeAll` storms), and a 1.36× lower-overhead profiler ([google/highway Releases](https://github.com/google/highway/releases)).

## 3. Side-by-Side Comparison

| Dimension                   | Rust `pulp` (`0.22.3`)                                                  | Google Highway `1.4.0` (via C-ABI)                                                                                                                                                               |
| --------------------------- | ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Build & Nix Hermeticity** | 100% pure Rust / Cargo; zero C++ compiler, CMake, or `libstdc++` needed | Requires Clang/GCC C++ toolchain (CMake or Bazel 8) plus `cc`/`bindgen` FFI glue ([google/highway Issue #3073](https://github.com/google/highway/issues/3073))                                   |
| **x86-64 Coverage**         | SSE / AVX2 / AVX-512 runtime dispatch                                   | SSE2 through AVX-512 (`AVX3_SPR`, `AVX3_ZEN4`) + `AVX10.2` float→int ([google/highway Releases](https://github.com/google/highway/releases))                                                     |
| **ARM64 & RISC-V Coverage** | AArch64 NEON; no SVE/SVE2, `i8mm`, or RVV runtime dispatch              | NEON, `NEON_BF16`, SVE/SVE2, **`i8mm`** (`vusdot`/`vusdotq`), and **RVV** ([google/highway](https://github.com/google/highway))                                                                  |
| **Sorting & Topology**      | Bring-your-own algorithms; no built-in SIMD sort or NUMA topology       | Built-in **`VQSort`** (large-array SIMD sort) + NUMA-aware `contrib/topology` & `ThreadPool` ([highway VQSort README](https://github.com/google/highway/blob/master/hwy/contrib/sort/README.md)) |
| **Wasm32 / Browser**        | First-class pure-Rust `wasm32` SIMD128 (`pulp-wasm-simd-flag`)          | Supported via C++→Wasm (`WASM_EMU256`), but complicates Rust-to-Wasm bundling                                                                                                                    |
| **Safety & Audit Surface**  | Safe Rust API encapsulating `unsafe` intrinsics                         | C++ FFI boundary requires `extern "C"` ABI verification and pointer/slice validation                                                                                                             |

## 4. Benchmarks, Trade-Offs & Failure Modes

### 4.1 `VQSort` Throughput vs. Small-Input Pessimization

In Highway's own `bench_sort` reproduction on a 3 GHz Intel Xeon 6154 (Skylake-X, AVX-512, 1 thread, `1e6` uniform `f32` keys), `VQSort` reached **1,143 MB/s** versus **54 MB/s** for LLVM's `std::sort`—roughly an order-of-magnitude speedup on large primitive arrays (and Highway notes scalar `pdqsort` is ~2× `std::sort`, leaving a multi-x SIMD margin for large arrays) ([highway VQSort README](https://github.com/google/highway/blob/master/hwy/contrib/sort/README.md)).

However, Highway's own maintainer notes two critical failure modes ([google/highway Issue #736](https://github.com/google/highway/issues/736)):

- **Small-Array Overhead**: For tiny inputs (`N = 2..16`), `VQSort` can be **2–4× slower** than scalar competitors due to vector setup and pivot-sampling overhead (576 bytes of random sampling + iterated median-of-3).
- **Frequency Downclocking**: Executing wide AVX2/AVX-512 instructions for brief micro-bursts can trigger Intel license-based downclocking or P-state transitions, hurting system-wide latency in ways isolated microbenchmarks hide ([google/highway Issue #736](https://github.com/google/highway/issues/736)).

### 4.2 FFI & Packaging Failure Modes

- **Build-Time & Cross-Compile Friction**: Adding C++ Highway to a Rust workspace breaks pure-Cargo cross-compilation (`cargo-zigbuild`, Nix `crane` `buildDepsOnly` caching) and introduces `libstdc++`/`libc++` linkage mismatches on musl, Android NDK, and macOS Universal2 targets.
- **LTO & Inlining Wall**: Without cross-language ThinLTO (matching exact Clang/LLVM versions between `rustc` and `clang++`), every C-ABI call into Highway pays a non-inlined function-call boundary. Fine-grained per-element or small-tile calls lose to inlined `pulp`.
- **ABI Drift**: Crossing `extern "C"` requires strict struct/slice layout discipline (`#[repr(C)]`, pointer + length) and automated ABI checks (see [`abi-cafe` & `libabigail`](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)).

## 5. Cross-Platform, Wasm & Android Implications

- **Wasm (`id` web / Cloudflare Workers)**: Stay 100% on `pulp` (`wasm32` `simd128`). Linking C++ Highway into a Rust `wasm32-unknown-unknown` binary adds Emscripten/Clang sysroot coupling and bloats `.wasm` artifacts.
- **Android (`arm64-v8a`)**: Most consumer Android SoCs expose NEON (and newer ARMv9 cores expose `i8mm`/SVE2), but `pulp` already covers NEON cleanly via `cargo-ndk` without C++ STL packaging (`libc++_shared.so`) or 16 KiB page-alignment surprises.
- **Linux Servers (`x86_64` AVX-512 / `AVX10.2`, `aarch64` Graviton `SVE`/`i8mm`, `riscv64` `RVV`)**: This is the **only** tier where Highway `1.4.0` justifies its C-ABI escape hatch—specifically for coarse-grained batch sorting (`VQSort`), quantized embedding dot products (`i8mm`/`dpbf16`), or NUMA-pinned compute workers.

## 6. Concrete Relevance to `developing-today/code`

- **`id` & `Roc`**: Keep all client, Wasm, and sync-engine crates strictly pure-Rust (`pulp`). Zero C++ dependencies keeps `Roc` host builds and `id` Wasm/Android artifacts fast, reproducible, and small.
- **`Fleet` & `Super`**: Default to `pulp` + `faer` for telemetry, indexing, and matrix math. If a `fleet` analytics or vector-search worker becomes CPU-bound on large primitive sorts (`>= 10k` elements) or `i8mm`/`bf16` quantization on ARM64/x86 servers, isolate Highway `1.4.0` behind an optional Cargo feature + `extern "C"` static library gated by a reproducible **>2× end-to-end benchmark win**.
- **`Launchpad`**: Keeping `pulp` as the default preserves `crane` incremental Nix build caching and avoids maintaining dual Clang/GCC C++ toolchains in CI for every PR.

## 7. Epistemic Audit (Facts vs. Claims vs. Speculation)

- **Verified Facts**: Google Highway `1.4.0` release date (Apr 22–23, 2026), dual Apache-2.0/BSD-3-Clause license, SVE re-enablement, `i8mm` for SVE/`NEON_BF16`, `AVX10.2` float→int, `RVV` ops, NUMA topology detection, `ThreadPool` autotuning, and 1.36× lower profiler overhead are verified from [google/highway Releases](https://github.com/google/highway/releases) and [google/highway](https://github.com/google/highway). `pulp` `0.22.3` (MIT), `Arch::new()` runtime dispatch, `WithSimd`, and `pulp-wasm-simd-flag` are verified from [sarah-quinones/pulp](https://github.com/sarah-quinones/pulp) and [crates.io/crates/pulp](https://crates.io/crates/pulp). The Xeon 6154 `VQSort` vs. `std::sort` figure (1,143 MB/s vs. 54 MB/s) and small-`N` (`2..16`) caveats are verified from [highway VQSort README](https://github.com/google/highway/blob/master/hwy/contrib/sort/README.md) and [google/highway Issue #736](https://github.com/google/highway/issues/736).
- **Vendor / Author Claims**: Highway authors characterize `VQSort` as ~10× faster than LLVM `std::sort` on large built-in-type arrays and highlight system-level AVX-512 downclocking risks on tiny problem sizes.
- **Speculation / Unverified Locally**: The `>2×` threshold for justifying a Highway C-ABI escape hatch in `developing-today/code` is an architectural policy heuristic; actual `pulp` vs. Highway `1.4.0` deltas on `fleet` workloads must be measured on target Nix/Linux hardware before adding any C++ dependency.

## 8. Sources

- [google/highway — GitHub Repository](https://github.com/google/highway)
- [google/highway — GitHub Releases (`1.4.0`)](https://github.com/google/highway/releases)
- [google/highway — `hwy/contrib/sort/README.md` (`VQSort` Benchmarks)](https://github.com/google/highway/blob/master/hwy/contrib/sort/README.md)
- [google/highway Issue #736 — `VQSort` Small-Array & Downclocking Analysis](https://github.com/google/highway/issues/736)
- [google/highway Issue #3073 — `1.4.0` Bazel BCR Packaging](https://github.com/google/highway/issues/3073)
- [sarah-quinones/pulp — GitHub Repository](https://github.com/sarah-quinones/pulp)
- [pulp (`0.22.3`) — crates.io](https://crates.io/crates/pulp)
- [pulp — docs.rs API Reference](https://docs.rs/pulp/latest/aarch64-apple-darwin/pulp/)
- [sarah-quinones/faer-rs — GitHub Repository](https://github.com/sarah-quinones/faer-rs)
