# Google Highway 1.4.0 (SVE/i8mm, AVX10.2, RVV & NUMA Topology) vs. Rust `pulp` (Late 2026 Refresh)

- **Slug**: `google-highway-140-sve-i8mm-avx102-numa-topology-and-rust-pulp-2026`
- **Category**: Portable SIMD, Runtime Dispatch & Performance Engineering
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Highway 1.4.0 vs. Rust pulp Microkernel Dispatch Audit Starter](./highway-140-vs-rust-pulp-microkernel-dispatch-audit-starter.md)
  - [Google Highway 1.4.0 Length-Agnostic SIMD & Wasm128 (2026)](./google-highway-140-length-agnostic-simd-runtime-dispatch-and-wasm128-2026.md)
  - [Google Highway 1.4.0 vs. Rust pulp & OpenBLAS for SIMD Kernels Starter](./google-highway-140-vs-rust-pulp-and-openblas-for-simd-kernels-starter.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

**Google Highway `1.4.0`** (released April 22–23, 2026, dual **Apache-2.0 / BSD-3-Clause**) remains the gold standard for C++ length-agnostic portable SIMD with automatic runtime dispatch—spanning x86 (`SSE2`→`AVX-512`/`AVX10.2`), ARM (`NEON`, `SVE`/`SVE2`, `i8mm`, `NEON_BF16`), RISC-V (`RVV`), POWER, s390x, LoongArch, and `WASM_EMU256`/`Wasm128` ([google/highway Releases](https://github.com/google/highway/releases), [google/highway](https://github.com/google/highway), [CRAN highway Dec 2026](https://highway.louisaslett.com/news/index.html)). Beyond raw SIMD ops, `1.4.0` expanded into full compute-kernel infrastructure: **`ThreadPool` autotuning** (avoiding `WakeAll` storms), **NUMA topology detection** on Linux/Windows/Apple, and a **1.36× lower-overhead profiler** with concurrency stats.

## 2. Key `1.4.0` Additions & Ecosystem Reach

| Area                       | Highway `1.4.0` Capability                                                                                                                                                                                                                  | Practical Impact                                                                                      |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| **ARM & x86 ISA Coverage** | Re-enabled **SVE**, added **`i8mm`** for SVE/`NEON_BF16`, **`AVX10.2`** float→int, `dpbf16` `WidenMulPairwiseAdd`, `SumOfMulQuadAccumulate`, `MulByPow2` ([google/highway Releases](https://github.com/google/highway/releases))            | Covers modern AI/quantization (`i8mm`, `bf16`) and next-gen Intel/AMD/ARM server ISAs from one source |
| **RISC-V (`RVV`)**         | Runtime-dispatch groundwork, tuple support, superoptimizer-tuned ops, offline-CPU topology handling ([google/highway Releases](https://github.com/google/highway/releases))                                                                 | Future-proofs vector length-agnostic kernels for RISC-V SBCs and servers                              |
| **Runtime Infrastructure** | `contrib/topology` NUMA node detection (Linux/Windows/Apple), `ThreadPool` autotuning avoiding `WakeAll`, `VQSort` SIMD sorting, profiler with 1.36× lower overhead ([google/highway Releases](https://github.com/google/highway/releases)) | Eliminates bespoke thread-pinning and NUMA-discovery glue in C++ compute libraries                    |
| **Language Ecosystem**     | Bundled into a new **CRAN** R package on **December 12, 2026** covering POWER, s390x, RISC-V, LoongArch, and Wasm ([CRAN highway](https://highway.louisaslett.com/news/index.html))                                                         | Demonstrates Highway's reach as an embeddable C++ SIMD substrate                                      |

## 3. Highway `1.4.0` vs. Pure-Rust `pulp` / `std::simd`

- **When Pure-Rust (`pulp` / `faer`) Wins**: For Rust-first services (`id`, `fleet`, Wasm plugins), crossing a C++ FFI boundary just to invoke Highway adds CMake/Nix build complexity and ABI serialization overhead. Pure-Rust `pulp` (safe runtime dispatch over x86-64/NEON/Wasm128) keeps builds hermetic and zero-C++.
- **When Highway `1.4.0` Wins**: If a workload already links C++ (image/video codecs, `VQSort` heavy sorting, SVE/`i8mm`/RVV quantization kernels where Rust intrinsics are not yet stabilized), Highway `1.4.0` delivers unmatched multi-ISA dispatch and NUMA-aware thread pools out of the box.

## 4. Concrete Relevance to `developing-today/code` (`fleet`, `id` & Nix)

- **Boundary Rule**: Keep pure-Rust crates on `pulp` / `faer` for hermetic Nix & Wasm builds; only pull in Highway `1.4.0` via C-ABI wrapper if profiling proves a hot C++ kernel needs `VQSort`, `i8mm`, `AVX10.2`, or `RVV` before Rust stabilizes those intrinsics.

## 5. Verification & Epistemic Notes

- **Verified Facts**: Google Highway `1.4.0` release date (Apr 22–23, 2026), dual Apache-2.0/BSD-3-Clause license, SVE re-enablement, `i8mm` for SVE/`NEON_BF16`, `AVX10.2` float→int, `RVV` runtime-dispatch groundwork/tuples, `ThreadPool` autotuning (avoiding `WakeAll`), NUMA topology detection (Linux/Windows/Apple), 1.36× lower profiler overhead, and Dec 12, 2026 CRAN release bundling `1.4.0` are verified directly from `github.com/google/highway` and `highway.louisaslett.com`.
