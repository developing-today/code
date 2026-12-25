# OpenBLAS `DYNAMIC_ARCH` Pitfalls (`#5713`), Level-3 BLAS/`GETRF` Race Fixes, `Fil-C` Memory-Safe C Builds, ILP64 ABI, and Eigen Dec 2026 Zen 5 Benchmarks (2026)

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`lane3-b076`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: Nix / NixOS packaging, Threadripper Homelab, Apple Silicon node evaluation, `id` / `Fleet` FFI & performance engineering
- **Related catalog notes**:
  - [OpenBLAS `0.3.34`–`0.3.35` (2026): Zen 5, Apple M `SSYRK`, and LLVM AVX-512 Refresh](./openblas-0334-to-0335-2026-zen5-apple-m-ssyrk-and-llvm-avx512-refresh.md)
  - [OpenBLAS `0.3.34` vs. BLIS and Apple Accelerate SME for macOS Nix Builds](./openblas-0334-vs-blis-and-apple-accelerate-sme-for-macos-nix-builds.md)
  - [`faer` `0.24.4` vs. OpenBLAS `0.3.33` (2025–2026): Pure-Rust SIMD Linear Algebra Microkernels and Hermetic Nix/Wasm Builds](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
  - [`colmat` `0.3.6` and `threadteam-rs` (Dec 2026): Caller-Owned Thread Teams, LAPACK 3.12 Validation vs. `faer` and OpenBLAS](./colmat-036-and-threadteam-rs-dec-2026-caller-owned-thread-teams-lapack-312-validation-vs-faer-and-openblas-2026.md)
  - [OpenBLAS `0.3.31` `WASM128` and `DYNAMIC_ARCH` Nix Packaging](./openblas-0331-wasm128-and-dynamic-arch-nix-packaging.md)
  - [Rust `bindgen` `0.71`–`0.73.2` & `cbindgen` `0.28`–`0.29.3` (2025–2026): Rust 2024, C23 ABI, and DLL FFI Soundness](./rust-bindgen-071-to-0732-and-cbindgen-028-to-0293-2025-2026-rust-2024-c23-abi-and-dll-ffi-soundness-2026.md)

## Executive Summary

When packaging **OpenBLAS** in Nix or linking it across heterogeneous fleets (AMD Zen 4/5 Threadripper servers, Apple Silicon laptops/nodes, and Windows/Linux ARM64 hosts), four late-2026 engineering findings matter directly for correctness, ABI safety, and benchmark fidelity:

1. **`DYNAMIC_ARCH` runtime dispatch pitfalls (`OpenBLAS#5713` & Eigen Dec 2026 Zen 5 Benchmarks)**: Distro/CMake `DYNAMIC_ARCH` builds frequently mis-select kernels at runtime — notably selecting **`Cooperlake`** on AMD Zen 4/5 (observed both in [`OpenBLAS#5713`, Mar 26, 2026](https://github.com/OpenMathLib/OpenBLAS/issues/5713) and in [Eigen's Dec 2026 AMD Zen 5 benchmark suite](https://libeigen.gitlab.io/benchmarks/2026-09-zen5-blas-lapack/) running Ubuntu's `OpenBLAS 0.3.32 DYNAMIC_ARCH` OpenMP package), failing to switch cleanly between `VORTEX` (M1–M3) and `VORTEXM4` (M4/M5) under CMake `-DDYNAMIC_LIST="VORTEX;VORTEXM4"`, and suffering Make-vs-CMake parity gaps ([OpenBLAS Build System Docs](http://www.openmathlib.org/OpenBLAS/docs/build_system/)).
2. **Concurrency, memory-safety, and error-handling fixes in recent OpenBLAS releases ([`OpenMathLib/OpenBLAS` Releases](https://github.com/OpenMathLib/OpenBLAS/releases))**:
   - Fixed **race conditions between concurrent calls to Level-3 BLAS functions** caused by inadvertent use of non-unified locks, plus a race condition in **`GETRF`** and spurious NaN guards in reimplemented `?LAED3`.
   - Fixed out-of-bounds/unrelated memory access in C fallback versions of LAPACK `ILAENV` and `IPARMQ`.
   - Added a **BLAS extension to override the default error handler (`XERBLA`)**, letting host languages (Rust/Zig/Roc FFI) intercept invalid-argument errors cleanly instead of aborting or printing to stdout.
   - Added **compilation support for `Fil-C`**, the experimental LLVM-based memory-safe C toolchain, enabling memory-safety auditing of C BLAS/LAPACK paths without rewriting kernels.
3. **Make vs. CMake & `DYNAMIC_ARCH` performance parity**: OpenBLAS documents **Make** as the authoritative build system while noting small behavioral differences in CMake ([Build System Docs](http://www.openmathlib.org/OpenBLAS/docs/build_system/)); recent releases fixed CMake SME runtime detection in `DYNAMIC_ARCH`, restored a Windows-on-Arm `DYNAMIC_ARCH` fix dropped in `0.3.33`, and propagated extra CPU-specific parameters into `DYNAMIC_ARCH` configs to close performance gaps vs. single-target builds.
4. **LP64 vs. ILP64 (`INTERFACE64=1`) ABI cliff**: Building with `INTERFACE64=1` switches Fortran/C BLAS integer arguments from 32-bit (`LP64`) to 64-bit (`ILP64`), which is **binary-incompatible** with standard LP64 libraries and requires explicit symbol suffixing/packaging separation (as conda-forge does via separate `openblas-ilp64` packages; [Anaconda `openblas-ilp64`](https://anaconda.org/channels/conda-forge/packages/openblas-ilp64/files)).

## 1. Key Failure Modes & Guardrails for Nix, FFI, and Multi-Arch Fleets

| Risk Area | Verified Mechanism / Evidence | Concrete Mitigation for `developing-today/code` |
| --- | --- | --- |
| **Silent `DYNAMIC_ARCH` kernel mismatch** | Ubuntu `OpenBLAS 0.3.32` (`DYNAMIC_ARCH`) selected `Cooperlake` on Zen 5 ([Eigen Dec 2026](https://libeigen.gitlab.io/benchmarks/2026-09-zen5-blas-lapack/)); `#5713` showed CMake `VORTEX;VORTEXM4` detection gaps on Apple Silicon and missing AArch64 core reporting. | Log `openblas_get_corename()` at startup/benchmark init; prefer authoritative **Make** builds in Nix over CMake when targeting `DYNAMIC_ARCH`, or pin explicit single-target Nix derivations (`TARGET=ZEN` / `VORTEXM4`) for dedicated homelab nodes. |
| **Concurrent Level-3 BLAS / `GETRF` lock races** | Older OpenBLAS releases used non-unified locks across concurrent Level-3 BLAS calls and had a `GETRF` race ([OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases)). | Enforce OpenBLAS >= `0.3.34`/`0.3.35` in Nixpkgs overlays when multi-threaded Rust/Go workers invoke BLAS concurrently, or evaluate pure-Rust `faer` / caller-owned thread teams (`colmat`/`threadteam-rs`). |
| **Hostile `XERBLA` abort on FFI boundary** | Default BLAS `XERBLA` prints to Fortran stdout or terminates the process on bad dimensions. | Register a custom **`XERBLA` override** in any Rust/Zig/Roc FFI wrapper around OpenBLAS so dimension errors translate into typed `Result` errors rather than process aborts. |
| **LP64 / ILP64 ABI mismatch** | Mixing `INTERFACE64=1` (64-bit `blasint`) with 32-bit FFI bindings causes silent stack/pointer corruption. | Never mix LP64 and ILP64 in the same `DT_NEEDED` graph without distinct sonames/symbol prefixes (`64_`); assert `sizeof(blasint)` at `build.rs` / FFI init time. |

## 2. Concrete Relevance to `developing-today/code`

1. **Benchmark hygiene on Threadripper & Apple Silicon**: Before comparing OpenBLAS against `faer`, Eigen, AMD AOCL, or Apple Accelerate on our Threadripper or Apple Silicon nodes, assert `openblas_get_corename()` and verify Make-built `0.3.34+` binaries so `DYNAMIC_ARCH` does not silently fall back to `Cooperlake` or generic ARMv8.
2. **Safer C-ABI boundaries**: Use OpenBLAS's `XERBLA` override hook + `sizeof(blasint)` compile-time checks in any Rust/Zig/Roc FFI crate, and track **Fil-C** builds as a memory-safety fuzzing/CI signal for C math dependencies.
3. **Hermetic Wasm/Android preference**: Keep pure-Rust `faer` as the default for Wasm and Android (`id` / `Super`) where OpenBLAS's Fortran/C/LP64-vs-ILP64 build matrix adds unnecessary cross-compilation risk, reserving OpenBLAS for Linux/macOS Nix server workloads where tuned BLAS/LAPACK throughput is required.

## References

1. [Eigen — *Eigen vs. BLAS/LAPACK Libraries, AMD Zen 5 (December 2026)* (OpenBLAS `0.3.32` `DYNAMIC_ARCH` `Cooperlake`, Intel oneMKL `2025.3`, AMD AOCL)](https://libeigen.gitlab.io/benchmarks/2026-09-zen5-blas-lapack/)
2. [`OpenMathLib/OpenBLAS` Issue #5713 — *`DYNAMIC_ARCH` Woes (`VORTEX`/`VORTEXM4`, Zen 4/5 `Cooperlake`, Windows on ARM)* (Mar 26, 2026)](https://github.com/OpenMathLib/OpenBLAS/issues/5713)
3. [`OpenMathLib/OpenBLAS` Releases — Level-3 BLAS & `GETRF` Race Fixes, `XERBLA` Override, `Fil-C` Support, CMake SME `DYNAMIC_ARCH` Fixes](https://github.com/OpenMathLib/OpenBLAS/releases)
4. [OpenBLAS Docs — *Build System (Make vs. CMake, `DYNAMIC_ARCH`, `DYNAMIC_LIST`, `INTERFACE64` ILP64 vs. LP64)*](http://www.openmathlib.org/OpenBLAS/docs/build_system/)
5. [Anaconda conda-forge — `openblas-ilp64` (`0.3.34` Multi-Arch ILP64 Packaging)](https://anaconda.org/channels/conda-forge/packages/openblas-ilp64/files)
