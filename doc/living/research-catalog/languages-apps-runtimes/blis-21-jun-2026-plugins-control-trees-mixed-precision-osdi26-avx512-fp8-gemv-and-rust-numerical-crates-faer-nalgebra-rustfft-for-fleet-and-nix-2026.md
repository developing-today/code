# BLIS 2.1 (Jun 2026) Out-of-Tree Plugins, Mutable Control Trees & Mixed-Precision Compute, OSDI '26 AVX-512 FP8 GEMV Kernels, and Pure-Rust Numerical Crates (`faer`, `nalgebra`, `linfa-linalg`, `rustfft`) for `fleet`, `id`, and Nix

- **Status**: Living Research Reference (December 2026)
- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`Refs #20785`)
- **Scope**: **Flame BLIS `2.1`** (Jun 25, 2026 — out-of-tree binary-only kernel plugins, mutable Level-3 control-tree API, full mixed-precision/mixed-domain compute, `BLIS_ARCH_TYPE` runtime override, and `gemmsup` threading UAF fix), **OSDI '26 AVX-512 FP8 post-scaling GEMV kernels**, and the **late-2026 pure-Rust numerical crate landscape** (`faer` `0.24.4`, `nalgebra` `0.35.0`, `linfa-linalg` `0.3.0`, `rustfft` `6.4.1`, `realfft` `3.5.1`) evaluated for `developing-today/code` (`id`, `fleet`, `roc`, and Nix/Threadripper homelab).

## 1. Executive Summary

By late 2026, CPU linear algebra and numerical computing have moved beyond the binary choice of *"link OpenBLAS vs. hand-roll SIMD"*. Three distinct developments reshape how systems engineers structure high-performance kernels and dynamic-library ABI boundaries:

1. **BLIS `2.1` (June 25, 2026) Turns BLAS into an Extensible Runtime Framework**: Unlike monolithic C/Fortran BLAS libraries where custom microkernels require forking the upstream build tree, **BLIS `2.1`** introduces **out-of-tree plugins** (`docs/PluginHowTo.md`) that compile and register user-defined reference or architecture-specific kernels against an **installed binary-only BLIS distribution**—allowing external kernels to participate directly in BLIS's runtime hardware dispatch ([flame/blis Releases](https://github.com/flame/blis/releases)). Alongside plugins, BLIS `2.1` adds a **mutable Level-3 control-tree API** (customizing packing, computation kernels, blocksizes, and external parameters for `gemm`/`syrk`), **full mixed-precision & mixed-domain Level-3 computation** (e.g., FP64 I/O with FP32 internal compute via `obj_t` computational precision and `func2_t`), a **`BLIS_ARCH_TYPE=<name>`** runtime architecture override, and a critical **`gemmsup` threading use-after-free fix**.
2. **Specialized Post-Scaling AVX-512 FP8 GEMV Beats General BLAS by 4–5× on CPU MoE Inference (OSDI '26)**: In June 2026, Wang et al. (*OSDI '26*) demonstrated that general-purpose BLAS libraries leave massive memory bandwidth on the table for native FP8 Mixture-of-Experts (MoE) CPU inference: their **AVX-512 post-scaling FP8-BF16 dot-product GEMV kernel** avoids FP32 in the hot path (~36-cycle latency, 12 cycles per 16-element iteration), delivering **4–5× lower latency** than existing BLAS libraries and **815 GB/s** measured memory bandwidth on a dual-socket AVX-512 host without dedicated FP8 silicon ([arXiv:2606.10493](https://arxiv.org/html/2606.10493v1); [USENIX OSDI '26 PDF](https://www.usenix.org/system/files/osdi26-wang-wenxin.pdf)).
3. **Pure-Rust Numerical Crates Mature Without a Single Blessed Array Standard (Dec 2026)**: Because the Rust project deliberately declined (accepted 2026 project goal) to bless a single NumPy-shaped array crate, the ecosystem settled into specialized, zero-C-toolchain crates ([Are We Learning Yet? Scientific Computing](https://www.arewelearningyet.com/scientific-computing/)): **`nalgebra` `0.35.0`** (`22.2M` downloads/90d, Apache-2.0) for geometry/small-to-medium matrices, **`faer` `0.24.4`** (`2.6M`/90d, MIT) + **`faer-ext` `0.8.0`** for high-performance dense linear algebra without OpenBLAS/Fortran Nix overhead, **`linfa-linalg` `0.3.0`** (Dec 12, 2026) for pure-Rust `ndarray` decompositions, and **`rustfft` `6.4.1`** (`15.1M`/90d) + **`realfft` `3.5.1`** (`7.4M`/90d) for FFTs.

## 2. BLIS 2.1 (June 25, 2026) Architecture & ABI Innovations

| Feature | BLIS `2.1` Mechanism | Engineering Impact vs. Traditional OpenBLAS |
| --- | --- | --- |
| **Out-of-Tree Binary Plugins** | Compile user-defined reference + arch-tuned kernels against an installed binary BLIS (`docs/PluginHowTo.md`); auto-dispatched at runtime ([flame/blis Releases](https://github.com/flame/blis/releases)). | Inject custom quantized/domain-specific microkernels (e.g., FP8/BF16 or fused activations) without maintaining a forked BLAS package in Nix. |
| **Mutable Level-3 Control Trees** | Clone a default `gemm`/`syrk` control tree and swap packing/compute kernels, blocksizes, or extra payload pointers (excluding `trsm`). | Fuses custom elementwise ops or non-standard strides cleanly into BLIS's cache-blocked GotoBLAS loop hierarchy. |
| **Mixed-Precision & Mixed-Domain** | All Level-3 ops (except `trsm`) accept independent `A`/`B`/`C`/`alpha`/`beta` precisions/domains + `obj_t` internal compute precision (`func2_t` castable to `func_t`). | Enables FP64 storage with FP32 compute (or real/complex mixing) without manual cast buffers; replaces removed `bli_*_front` functions. |
| **Runtime Dispatch Control** | **`BLIS_ARCH_TYPE=<name>`** selects a named sub-configuration at runtime (replacing undocumented numeric IDs). | Deterministic CI benchmarking and reproducible Nix/homelab testing across heterogeneous x86/ARM64 nodes. |
| **Safety & Bug Fixes** | Fixed **`gemmsup` threading use-after-free** and `bli_obj_imag_part` sub-matrix base-address bug; added C++17 level-0 macro test suite. | Eliminates subtle multi-threaded memory corruption on skinny/small-matrix paths (`gemmsup`) where OpenBLAS/BLIS threadpools are heavily exercised. |

## 3. OSDI '26 AVX-512 FP8 GEMV vs. General-Purpose BLAS

Standard BLAS (`OpenBLAS` `0.3.30`–`0.3.35`, `BLIS` `2.1`) excels at compute-bound Level-3 **GEMM** (`M, N, K` large) across FP32/FP64/BF16, but modern local LLM/MoE inference is heavily **memory-bandwidth-bound GEMV** (`M = 1` or tiny batch) with **FP8 weights**:

- **Why General BLAS Falls Short**: Casting FP8 weights to FP32 before calling SGEMV/SGEMM bloats memory traffic and burns ALU cycles on format conversion.
- **OSDI '26 Post-Scaling FP8-BF16 Kernel**: Keeps dot products in BF16 and applies scaling *after* vector accumulation—avoiding FP32 in the inner loop (~`36`-cycle latency, `12` cycles per 16-element AVX-512 iteration) to achieve **4–5× lower latency** than existing BLAS libraries and **815 GB/s** effective memory bandwidth on dual-socket AVX-512 CPUs ([arXiv:2606.10493](https://arxiv.org/html/2606.10493v1)).
- **Takeaway for Threadripper Homelab & `fleet`**: On AVX-512-capable Threadripper / EPYC CPUs without dedicated FP8 matrix units, **BLIS `2.1`'s out-of-tree plugin architecture** or dedicated Rust/AVX-512 kernels are the right vehicle for FP8/quantized GEMV—never rely on generic FP32 BLAS fallbacks.

## 4. Late-2026 Pure-Rust Numerical Ecosystem Snapshot

| Crate | Version (Late 2026) | 90-Day Downloads | License | Role & Trade-Offs |
| --- | --- | --- | --- | --- |
| **`nalgebra`** | `0.35.0` | `22.2M` | Apache-2.0 | Static/dynamic matrices, 2D/3D transforms; ideal for `roc` / game math / robotics. |
| **`rustfft` / `realfft`** | `6.4.1` / `3.5.1` | `15.1M` / `7.4M` | MIT / Apache-2.0 | Pure-Rust SIMD FFTs (zero FFTW GPL/C-ABI friction; Wasm & Android ready). |
| **`faer` / `faer-ext`** | `0.24.4` / `0.8.0` | `2.6M` / `62k` | MIT | High-performance pure-Rust dense BLAS/LAPACK replacement; avoids `ndarray` soundness issues and C/Fortran Nix build complexity. |
| **`linfa-linalg`** | `0.3.0` (Dec 2026) | `694k` | MIT / Apache-2.0 | Pure-Rust linear algebra routines directly on `ndarray` without `ndarray-linalg` (`0.18.1`) LAPACK C-linking. |

*Note*: OpenBLAS `0.3.30`–`0.3.33` (`Jun 2025`–`Apr 2026`) continued incremental hardware enablement (Intel Arrow Lake auto-detection, Apple M4 core/cache detection, GCC 15 MinGW fixes, `flang-new` detection, SBGEMM cast fix) ([Phoronix OpenBLAS 0.3.30](https://www.phoronix.com/news/OpenBLAS-0.3.30); [OpenBLAS Changelog](https://github.com/xianyi/OpenBLAS/blob/develop/Changelog.txt)), but still requires C/Fortran cross-compilation and careful threadpool isolation (`OPENBLAS_NUM_THREADS=1`) when linked into Tokio/Rayon Rust binaries.

## 5. Concrete Relevance to `developing-today/code` (`id`, `fleet`, `roc`, Nix/Homelab)

1. **Default to Pure-Rust Crates (`faer` `0.24.4`, `nalgebra` `0.35`, `rustfft` `6.4`) for `id`, `fleet`, and `roc`**: Eliminates C/Fortran ABI drift, `16 KB` Android `.so` packaging headaches, Wasm cross-compilation failures, and global BLAS threadpool contention with Tokio/Rayon—while staying 100% cache-friendly in our Cloudflare R2 Nix binary cache.
2. **Prefer BLIS `2.1` Over OpenBLAS Whenever a C-ABI Shared BLAS Is Required on Linux/Threadripper**: Use `BLIS_ARCH_TYPE=<name>` for reproducible Nix CI benchmarks, ensure BLIS `>= 2.1` (capturing the `gemmsup` UAF fix), and leverage BLIS `2.1`'s out-of-tree plugin API if custom quantized/fused microkernels are ever needed without forking upstream BLAS.
3. **Reserve Custom AVX-512 Post-Scaling Kernels for Local CPU MoE Inference**: If running FP8 MoE models on the Threadripper homelab cluster, do not route FP8 GEMV through generic SGEMV—use dedicated post-scaling AVX-512 kernels (per OSDI '26) or `CubeCL` GPU/SIMD backends.

## 6. Related Research Catalog Entries

- [OpenBLAS `0.3.34`, BLIS, and Apple Accelerate SME BLAS (2026 Refresh)](./openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh.md)
- [`faer` `0.24.4` vs. OpenBLAS `0.3.33` (2025–2026): Pure-Rust SIMD Linear Algebra Microkernels and Hermetic Nix/Wasm Builds](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
- [`colmat` `0.36` & `threadteam-rs` (Dec 2026): Caller-Owned Thread Teams, LAPACK 3.12 Validation vs. `faer` and OpenBLAS](./colmat-036-and-threadteam-rs-dec-2026-caller-owned-thread-teams-lapack-312-validation-vs-faer-and-openblas-2026.md)
- [CubeCL `0.11`–`0.12` & `cubek` (2025–2026): Rust 2024 Multi-Backend GPU Compute JIT, Pliron IR, WGPU/CUDA/Metal/CPU SIMD, and Nix Trade-Offs vs. `faer` and OpenBLAS](./cubecl-011-to-012-and-cubek-2025-2026-rust-2024-multi-backend-gpu-compute-jit-pliron-ir-wgpu-cuda-metal-cpu-simd-and-nix-tradeoffs-vs-faer-and-openblas-2026.md)
- [Google Highway `1.4.0`: Length-Agnostic SIMD Runtime Dispatch and `wasm128` (2026)](./google-highway-140-length-agnostic-simd-runtime-dispatch-and-wasm128-2026.md)
- [Julia `1.12`–`1.13`: `juliac` Trimmable Binaries, Privatize C-ABI, and `libblastrampoline` OpenBLAS (2026)](./julia-112-to-113-juliac-trimmable-binaries-privatize-c-abi-and-libblastrampoline-openblas-2026.md)

## 7. Primary Sources

| Source | Focus | URL |
| --- | --- | --- |
| `flame/blis` Releases (GitHub, Jun 25, 2026) | BLIS `2.1`: out-of-tree plugins, mutable Level-3 control trees, mixed-precision/domain `func2_t`, `BLIS_ARCH_TYPE`, `gemmsup` UAF fix | https://github.com/flame/blis/releases |
| `flame` GitHub Org | BLIS, `libflame`, `how-to-optimize-gemm`, `tblis-strassen` ecosystem activity | https://github.com/flame |
| Wang et al. (*OSDI '26*, arXiv:2606.10493) | AVX-512 post-scaling FP8-BF16 GEMV kernel (`4–5x` lower latency, `815 GB/s` dual-socket bandwidth) | https://arxiv.org/html/2606.10493v1 |
| USENIX OSDI '26 Proceedings PDF | CPU–GPU hybrid MoE inference & FP8 GEMV evaluation | https://www.usenix.org/system/files/osdi26-wang-wenxin.pdf |
| Are We Learning Yet? (Dec 2026) | Pure-Rust numerical crates: `faer` `0.24.4`, `nalgebra` `0.35.0`, `linfa-linalg` `0.3.0`, `rustfft` `6.4.1`, `realfft` `3.5.1` | https://www.arewelearningyet.com/scientific-computing/ |
| Phoronix (Jun 19, 2025) | OpenBLAS `0.3.30`: Arrow Lake, Apple M4 core/cache detection, GCC 15 MinGW, `flang-new` | https://www.phoronix.com/news/OpenBLAS-0.3.30 |
| `OpenBLAS` Changelog (GitHub, Mar–Apr 2026) | OpenBLAS `0.3.32`–`0.3.33` incremental fixes (`SBGEMM` cast fix) | https://github.com/xianyi/OpenBLAS/blob/develop/Changelog.txt |
