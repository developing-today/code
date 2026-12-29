# LIBXSMM 2.0 & Tensor Processing Primitives (TPP, 2025–2026): JIT Small-Matrix GEMM, AVX-512 / AMX & ARM64 SME Codegen, `tpp-mlir`, W^X & C ABI Boundaries, and Trade-Offs vs. OpenBLAS `0.3.34`, BLIS `2.1`, and `faer` for `fleet` and Nix

- **Slug**: `libxsmm-20-tpp-2025-2026-jit-small-gemm-avx512-amx-arm64-sme-tpp-mlir-wx-abi-and-vs-openblas-0334-blis-21-and-faer-for-fleet-and-nix-2026`
- **Category**: Languages, Apps & Runtimes (Lane 3)
- **Status**: Completed (2026-12-29)
- **Last Researched**: 2026-12-29
- **Next Refresh**: 2027-06-29
- **Refs**: `#20785`
- **Related Catalog Articles**:
  - [OpenBLAS `0.3.34`, BLIS & Apple Accelerate SME BLAS (2026 Refresh)](./openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh.md)
  - [BLIS `2.1` (Jun 2026) Plugins, Control Trees, FP8 GEMV & Rust Numerical Crates (`faer`, `nalgebra`, `rustfft`)](./blis-21-jun-2026-plugins-control-trees-mixed-precision-osdi26-avx512-fp8-gemv-and-rust-numerical-crates-faer-nalgebra-rustfft-for-fleet-and-nix-2026.md)
  - [`abi-cafe` & `libabigail` (`abidiff`) Cross-Compiler C ABI Verification for Rust, Zig & Roc DLL Boundaries (2026)](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
  - [ELF `IFUNC`, Relocation-Time Execution, `DT_RELR` & Safe CPU Dispatch for `id`, `fleet` & Roc DLLs (2026)](./elf-ifunc-relocation-time-execution-weird-elf-machines-dt-relr-and-safe-cpu-dispatch-for-id-fleet-and-roc-dll-boundaries-2026.md)
  - [Android 16 KB Page-Size Enforcement (2025–2027), NDK r28 ELF Alignment & Rust/Zig `.so` Packaging](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
  - [Perfetto v59 Android/Linux Tracing, Rust SDK & PerfettoSQL (2026)](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)

## 1. Executive Summary

**LIBXSMM** (BSD-3-Clause; [libxsmm/libxsmm](https://github.com/libxsmm/libxsmm), [ReadTheDocs](https://libxsmm.readthedocs.io/)) is a specialized C/Fortran library for **small dense/sparse matrix multiplications (SMM)**, **batch-reduce GEMM (BRGEMM)**, and **Tensor Processing Primitives (TPP)** powered by a built-in **runtime JIT machine-code generator**. Unlike general-purpose Goto-algorithm BLAS libraries ([OpenBLAS `0.3.34`](./openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh.md), [BLIS `2.1`](./blis-21-jun-2026-plugins-control-trees-mixed-precision-osdi26-avx512-fp8-gemv-and-rust-numerical-crates-faer-nalgebra-rustfft-for-fleet-and-nix-2026.md)) that target large matrices via multi-level cache blocking and packing, LIBXSMM specializes in small and skinny shapes—typically $(M \cdot N \cdot K)^{1/3} \le 64$—where BLAS dispatch overhead, packing costs, and premature multithreading dominate runtime ([OpenBLAS #4580](https://github.com/OpenMathLib/OpenBLAS/issues/4580)).

Through **2025–2026**, LIBXSMM evolved in three notable directions:

1. **LIBXSMM 2.0 & `tpp-mlir` decoupling**: Deep-learning operators moved to the companion `libxsmm-dnn` repository while core TPP nanokernels became a compiler-composable backend in [`libxsmm/tpp-mlir`](https://github.com/libxsmm/tpp-mlir) (backing 2025–2026 papers on MLIR nanokernels and space-filling-curve matmuls).
2. **Multi-architecture JIT expansion (`AVX-512` / `AMX` + `ARM64 SME` + `RISC-V RVV`)**: LIBXSMM now emits runtime kernels across x86-64 (`AVX-512` VNNI/BF16, Intel `AMX`), AArch64 (`NEON`, `SVE`, `SME` with Transpose-A and strided BRGEMM), RISC-V (`RVV`), and `ppc64le` ([Fedora Packages](https://packages.fedoraproject.org/pkgs/libxsmm/libxsmm/), [LIBXSMM Releases](https://github.com/libxsmm/libxsmm/releases)). On Apple M4 Pro `ARM SME` (`SVL=512`), [IPDPS 2026 / arXiv:2512.21473](https://arxiv.org/html/2512.21473v1) verified that LIBXSMM's `16×64` and `64×16` micro-kernels utilize all four `ZA` tiles at matrix edges, outperforming OpenBLAS and KleidiAI's 2-tile boundary handling.
3. **Clear boundary for `developing-today/code`**: LIBXSMM is **not** a general BLAS/LAPACK replacement ([RIKEN FugakuNEXT May 2026](https://www.r-ccs.riken.jp/fugaku-next/fugakunext_basicdesign-technicalreport_en.pdf)), and its runtime JIT (`PROT_EXEC` pages) is incompatible with Wasm and restricted on iOS / hardened Android W^X policies. For **`fleet` Linux/Nix HPC or scientific workloads** with heavy small-matrix GEMM, LIBXSMM pairs cleanly with OpenBLAS/BLIS; for **portable Rust/Wasm/Android** (`id`, `roc-arcade`), pure-Rust **`faer`** remains the safer default.

---

## 2. Architecture, JIT Engine & C/Fortran ABI Surface

### 2.1 Runtime JIT Code Generation & Dispatch Cache

Instead of shipping thousands of statically compiled micro-kernels for every $(M, N, K, \text{lda}, \text{ldb}, \text{ldc})$ tuple, LIBXSMM compiles exact-shape assembly directly into executable memory at runtime on first dispatch and caches the function pointer in an internal thread-safe registry:

- **Zero-overhead specialization**: Exact loop bounds are baked into immediates, eliminating tail-mask branches and packing overhead for small/skinny shapes.
- **Explicit GEMM constraints**: Native LIBXSMM GEMM micro-kernels restrict `Alpha = 1`, `Beta ∈ {0, 1}`, and `TransA = 'N'` (with Transpose-A added selectively in newer SME/TPP paths) ([libxsmm/libxsmm](https://github.com/libxsmm/libxsmm)).
- **Explicit lifecycle**: `libxsmm_init()` pays one-time CPUID/dispatch setup up front; `libxsmm_finalize()` frees JIT buffers cleanly (also invoked automatically at process exit).
- **Profiling integration**: LIBXSMM natively emits symbol maps for **Linux `perf`** and **Intel VTune Amplifier**, preventing JIT kernels from showing up as opaque `[unknown]` frames in flamegraphs ([libxsmm.readthedocs.io](https://libxsmm.readthedocs.io/)).

### 2.2 Library Split, Packaging & Build Modes

LIBXSMM exposes three distinct C/Fortran linking models:

1. **Classic ABI Libraries** (CMake default static; `-DBUILD_SHARED_LIBS=ON` for `.so`/`.dylib`):
   - `libxsmm` (`libxsmm::libxsmm`): Thread-safe core library (takes caller-managed thread IDs; zero internal OpenMP dependency).
   - `libxsmmext`: Optional OpenMP-enabled extension library required when calling `*_omp` entry points.
   - `libxsmmf` (`libxsmm::libxsmmf`): Fortran module interface (automatically built when a Fortran compiler is present).
2. **Header-Only C/C++ Mode**: Including generated `libxsmm_source.h` embeds the `src/` tree directly into a translation unit.
3. **Zero-Config Mode & Static Fallback**: Defining `-DLIBXSMM_DEFAULT_CONFIG` allows third-party build systems (including Rust `build.rs` / Cargo native crates) to compile LIBXSMM without running its Makefile header generator (C/C++ only, not Fortran). As a last resort on environments where JIT is disabled or unsupported, `make INTRINSICS=1` forces a static code path ([libxsmm/libxsmm](https://github.com/libxsmm/libxsmm)).

---

## 3. 2025–2026 Ecosystem: `tpp-mlir`, ARM SME & Rust Integration

### 3.1 `tpp-mlir` & Compiler-Composed Nanokernels

In `libxsmm/tpp-mlir` (formerly `tpp-sandbox`), LIBXSMM's Tensor Processing Primitives serve as the lowering target for MLIR linear-algebra passes ([libxsmm/tpp-mlir](https://github.com/libxsmm/tpp-mlir)), supporting three 2025–2026 research milestones:

- **VECTORIZER (2025)**: _Library Liberation: Competitive Performance Matmul Through Compiler-composed Nanokernels_.
- **CACHE (2026)**: _Space Filling Curves is All You Need: Communication-Avoiding Matrix Multiplication Made Simple_.
- **DSL (2026)**: _Bridging Tiled Domain-Specific Languages to CPU Matrix Accelerator via MLIR Nano-Kernels_.

### 3.2 ARM SME (`Apple M4 Pro` / ARMv9) Evaluation (Dec 2025 / IPDPS 2026)

_Demystifying ARM SME to Optimize General Matrix Multiplications_ ([arXiv:2512.21473](https://arxiv.org/html/2512.21473v1), [IPDPS 2026](https://www.computer.org/csdl/proceedings-article/ipdps/2026/060200b233/2hJUChWuiaY)) systematically benchmarked **LIBXSMM**, **OpenBLAS**, **KleidiAI**, **Apple Accelerate**, and **MpGEMM** on an Apple M4 Pro (`SVL = 512` bits, four `16×16` FP32 `ZA0.S`–`ZA3.S` outer-product tiles, shared 16 MB L2 per 5 P-cores):

- **Where LIBXSMM wins**: With `SVL = 512`, utilizing all four `ZA` tiles allows `32×32`, `16×64`, and `64×16` micro-kernels. LIBXSMM generates **`16×64` and `64×16` edge micro-kernels** that keep all four `ZA` tiles busy on skinny/irregular boundaries, whereas OpenBLAS and KleidiAI fall back to 2 tiles at boundaries.
- **Where LIBXSMM loses**: On large DeepSeek/LLaMA GEMMs, LIBXSMM lacks multi-level L2/L3 cache blocking and dual-matrix packing; **MpGEMM** (combining Goto-style cache blocking with 4-Z-register grouped loads) reached up to **94% of peak SME throughput** and **1.23x speedup over Apple Accelerate**.

### 3.3 Rust & Scientific Ecosystem Integration (2025–2026)

- **CP2K & `cp2k-rs` (Dec 2026)**: CP2K reintegrated `LIBXS`, `LIBXSTREAM`, and `LIBXSMM` (`#5343`, [cp2k/cp2k releases](https://github.com/cp2k/cp2k/releases)), and December 2026's [`cp2k-rs`](https://arxiv.org/html/2612.13326v1) demonstrated statically linking LIBXSMM via dedicated small Rust build crates.
- **`llmlip.rs`**: Uses selectable backends (`accelerate-blas` on macOS, `openblas`, `intel-mkl`, and `libxsmm`) behind a pure-Rust/C-ABI CLI without Python or PyTorch ([mizukami-group/llmlip.rs](https://github.com/mizukami-group/llmlip.rs)).
- **Distro Packaging Lag**: Debian `stable`/`unstable` remained pinned at `libxsmm 1.17-4` through late 2026 (with testing migration blocked by `#1097291` and broken `debian/watch` upstream tracking; [Debian Package Tracker](https://tracker.debian.org/pkg/libxsmm)), meaning Linux/Nix deployments needing LIBXSMM 2.0 / SME / AMX must build from pinned upstream Git commits rather than distro packages.

---

## 4. Comparison: LIBXSMM 2.0 vs. OpenBLAS `0.3.34` vs. BLIS `2.1` vs. `faer`

| Dimension                     | LIBXSMM 2.0 (TPP)                                               | OpenBLAS `0.3.34`                                     | BLIS `2.1`                                          | Rust `faer`                                          |
| ----------------------------- | --------------------------------------------------------------- | ----------------------------------------------------- | --------------------------------------------------- | ---------------------------------------------------- |
| **License**                   | BSD-3-Clause                                                    | BSD-3-Clause                                          | BSD-3-Clause                                        | MIT                                                  |
| **Sweet Spot**                | Small/skinny GEMM ($(MNK)^{1/3} \le 64$), BRGEMM, sparse-block  | Medium/large GEMM + full BLAS/LAPACK                  | Medium/large GEMM, custom micro-kernel plugins      | Pure-Rust dense/sparse linear algebra (no C/Fortran) |
| **Execution Model**           | Runtime JIT assembly emission (`PROT_EXEC`)                     | Static handwritten asm + runtime CPUID dispatch       | Static micro-kernels + runtime control-tree plugins | Pure Rust + SIMD intrinsics (AOT)                    |
| **ARM64 SME Support**         | 4-tile `32×32`/`16×64`/`64×16` + Transpose-A BRGEMM             | Handwritten SME (2-tile edges; no SME2 multi-vec)     | Plugin-extensible; x86 AVX-512/FP8 focus            | Portable NEON/AVX; no runtime JIT                    |
| **Wasm / iOS / Android W^X**  | **Blocked** for JIT (`INTRINSICS=1` static fallback loses edge) | Native C/asm (no JIT); Android 16 KB ELF align needed | Native C/asm (no JIT)                               | **Full Wasm + Android + iOS** (`no_std` / pure Rust) |
| **Cache Tiling (Large GEMM)** | None (unrolling bloats I-cache on large shapes)                 | Full Goto L1/L2/L3 blocking                           | Full Goto L1/L2/L3 blocking                         | Full cache-blocked Goto-style Rust                   |

---

## 5. Failure Modes & Operational Traps

1. **Code-Size & I-Cache Explosion on Oversized Shapes**: Dispatching matrices with $(M N K)^{1/3} \gg 64$ into LIBXSMM unrolls $M$/$K$ loops excessively, bloating JIT code buffers and thrashing L1 instruction cache while missing L2/L3 data tiling ([libxsmm/libxsmm](https://github.com/libxsmm/libxsmm)). **Rule**: Enforce a strict shape threshold in callers and route larger GEMMs to OpenBLAS/BLIS/Accelerate.
2. **W^X / SELinux / Hardened-Sandbox `mprotect` Failures**: Runtime JIT requires writable-then-executable pages (`W^X` transitions). Containerized `fleet` workloads with `seccomp` blocking `memfd_create`/`mprotect(PROT_EXEC)`, SELinux `execmem` denials, or Android/iOS app sandboxes will fail JIT allocation silently or fall back to slow paths.
3. **OpenMP Symbol Mismatch (`libxsmm` vs. `libxsmmext`)**: Linking only `libxsmm` when calling `*_omp` entry points causes unresolved symbol errors; conversely, mixing `libxsmmext` OpenMP threads with a Rust `rayon` or `tokio` thread pool causes severe thread oversubscription.
4. **Debian/Distro ABI Drift (`1.17-4` vs. `2.0` `main`)**: Distro `libxsmm` packages lag years behind upstream `2.0` TPP APIs and ARM SME/AMX codegen; Nix flakes should pin upstream source directly and verify C ABI stability with `abidiff` ([`abi-cafe` & `libabigail`](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)).

---

## 6. Cross-Platform, Wasm & Android Implications

- **Wasm (`wasm32`)**: Because WebAssembly enforces strict Harvard architecture (no runtime writable-to-executable code pages), LIBXSMM's JIT cannot run inside Wasm. Use pure-Rust `faer` (with Wasm SIMD128) for browser/edge linear algebra.
- **Android (`aarch64-linux-android`)**: Android's SELinux `untrusted_app` domain restricts anonymous `execmem` mappings on modern API levels, and 16 KB ELF page-size alignment applies to any bundled `.so` ([Android 16 KB Enforcement](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)). Avoid LIBXSMM JIT in Android APKs (`id` mobile); prefer `faer` or AOT NEON/KleidiAI kernels.
- **Linux / macOS `fleet` & Nix**: Ideal target for LIBXSMM—especially on Threadripper / AVX-512 Linux nodes and Apple Silicon M4 SME workstations—using `libxsmm` (without `libxsmmext`) driven by Rust's own `rayon` worker pool to avoid OpenMP oversubscription.

---

## 7. Concrete Relevance to `developing-today/code` (`fleet`, Nix, Rust FFI)

1. **Two-Tier BLAS Dispatch for `fleet` Numerical Services**: If a `fleet` Rust service performs batched small-matrix math (e.g., physics/simulation batches, small-block embeddings, or scientific solvers), dispatch $(M N K)^{1/3} \le 64$ to `libxsmm` (static-linked via `-DLIBXSMM_DEFAULT_CONFIG`, caller-threaded via `rayon`, no `libxsmmext`) and route larger GEMMs to OpenBLAS `0.3.34` / BLIS `2.1` / Apple Accelerate.
2. **Nix Flake Hygiene**: Never pull `libxsmm` from Debian-era `1.17` tarballs when targeting AVX-512 AMX or Apple M4 SME; pin upstream `libxsmm/libxsmm` in Nix with `-DBUILD_SHARED_LIBS=OFF` (or verified `DT_RUNPATH` + `abidiff` gate) and enable `perf` `jitdump` symbols in profiling builds.
3. **Keep `id` & `roc-arcade` 100% JIT-Free for Linear Algebra**: Use `faer` / `nalgebra` across `id` and `roc-arcade` so identical code compiles cleanly to Linux, macOS, Android (16 KB aligned, W^X compliant), and Wasm without FFI or `PROT_EXEC` traps.

---

## 8. Verified Facts vs. Open Questions

- **Verified Facts**: BSD-3-Clause license, LIBXSMM 2.0 split (`libxsmm-dnn`, `tpp-mlir`), `libxsmm`/`libxsmmext`/`libxsmmf` ABI structure, `-DLIBXSMM_DEFAULT_CONFIG` & `INTRINSICS=1` modes, `Alpha=1`/`Beta∈{0,1}`/`TransA='N'` constraints, `AVX-512`/`AMX`/`NEON`/`SVE`/`SME`/`RVV` ISA support, Apple M4 Pro SME 4-tile edge micro-kernels (`arXiv:2512.21473`), Debian `1.17-4` lag, and `cp2k-rs` / `llmlip.rs` Rust bindings are directly verified from primary sources.
- **Open Questions**: End-to-end Rust FFI overhead of calling LIBXSMM JIT function pointers across `extern "C"` vs. pure-Rust `faer` for $8\times8$ through $32\times32$ batched FP32/BF16 workloads on AMD Threadripper (Zen 4/5 AVX-512) and Apple M4 SME needs direct microbenchmarking via `divan`/`gungraun`.

---

## 9. Primary References

1. Official repository & documentation — [`libxsmm/libxsmm`](https://github.com/libxsmm/libxsmm), [LIBXSMM Releases](https://github.com/libxsmm/libxsmm/releases), [LIBXSMM ReadTheDocs](https://libxsmm.readthedocs.io/), and [`libxsmm/tpp-mlir`](https://github.com/libxsmm/tpp-mlir).
2. ARM SME & GEMM comparative evaluation — _Demystifying ARM SME to Optimize General Matrix Multiplications_ (Dec 2025 / IPDPS 2026): [arXiv:2512.21473](https://arxiv.org/html/2512.21473v1), [IEEE IPDPS 2026](https://www.computer.org/csdl/proceedings-article/ipdps/2026/060200b233/2hJUChWuiaY).
3. HPC & BLAS ecosystem context — [OpenBLAS #4580 (small-matrix aarch64)](https://github.com/OpenMathLib/OpenBLAS/issues/4580), [RIKEN FugakuNEXT Basic Design Technical Report (May 2026)](https://www.r-ccs.riken.jp/fugaku-next/fugakunext_basicdesign-technicalreport_en.pdf), [Fedora `libxsmm` Package](https://packages.fedoraproject.org/pkgs/libxsmm/libxsmm/), [Debian `libxsmm` Package Tracker](https://tracker.debian.org/pkg/libxsmm).
4. Rust & scientific integrations — [`cp2k-rs` (arXiv:2612.13326, Dec 2026)](https://arxiv.org/html/2612.13326v1), [`cp2k/cp2k` Releases](https://github.com/cp2k/cp2k/releases), and [`mizukami-group/llmlip.rs`](https://github.com/mizukami-group/llmlip.rs).
