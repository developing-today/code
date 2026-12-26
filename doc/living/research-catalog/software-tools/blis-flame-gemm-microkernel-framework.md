# BLIS (`flame/blis`) — Portable Layered GEMM Microkernel Framework

- **Status:** `r2` (Promoted Deep Research)
- **Category:** `software-tool`
- **Lane:** `lane3-languages-apps-runtimes`
- **Tracking Issue(s):** `Refs #20785` (Research Epic)
- **Related Entries:** [`openblas-faer-blas-lapack-simd-abi.md`](openblas-faer-blas-lapack-simd-abi.md), [`rust-faer-pure-rust-linear-algebra.md`](rust-faer-pure-rust-linear-algebra.md), [`latency-ladder.md`](../crosscutting/latency-ladder.md)
- **Last Researched:** `2026-12-25`
- **Next Refresh:** `2027-03-25`
- **Primary Citations:**
  - [BLIS (`flame/blis`) FAQ & Architecture Reference](https://github.com/flame/blis/blob/master/docs/FAQ.md)
  - [BLIS SC13 Paper — Van Zee & van de Geijn (UT Austin FLAME)](https://www.cs.utexas.edu/~flame/pubs/sc13.pdf)
  - [AMD Optimizing CPU Libraries (AOCL) User Guide (`amd/blis`)](https://www.amd.com/content/dam/amd/en/documents/developer/version-4-2-documents/aocl/aocl-4-2-user-guide.pdf)
  - [SciPy v1.17.0 Manual — Debugging Linear Algebra & FlexiBLAS Runtime Switching](https://docs.scipy.org/doc/scipy-1.17.0/dev/contributor/debugging_linalg_issues.html)
  - [University of Michigan ARC — FlexiBLAS Documentation (`v3.5.0`)](https://documentation.its.umich.edu/arc-software/flexiblas)
  - [MSU ICER — Using BLAS and FlexiBLAS (`BLIS_NUM_THREADS`)](https://docs.icer.msu.edu/Using_BLAS_and_FlexiBLAS_to_speed_up_linear_algebra_operations/)

## 1. Executive Summary & Architectural Lineage

**BLIS** (BLAS-like Library Instantiation Software, 3-clause BSD license) originated at UT Austin's FLAME project as an internal layer of `libflame` before spinning off into a standalone C framework ([BLIS FAQ](https://github.com/flame/blis/blob/master/docs/FAQ.md), [SC13 Paper](https://www.cs.utexas.edu/~flame/pubs/sc13.pdf)). Where GotoBLAS2 and OpenBLAS hand-code large assembly inner kernels for each Level-3 BLAS operation, BLIS refactors the entire GotoBLAS cache-blocking loop nest into **portable C99** sitting atop a single minimal, architecture-specific **microkernel** containing only one loop.

Optimizing that single microkernel automatically accelerates virtually all Level-3 operations (`gemm`, `symm`, `trmm`, `trsm`, `syrk`, `herk`), making BLIS the preferred vehicle for rapid ISA bring-up (e.g., AMD Zen 4/5 via **`amd/blis` / AOCL-BLIS**, Arm SVE/SME, RISC-V RVV) while retaining full backward compatibility with traditional BLAS/CBLAS callers.

## 2. Core Mechanics: Microkernel Isolation, Generalized Strides & `1m` Complex

- **Microkernel vs. Macrokernel Split**: BLIS decomposes GotoBLAS's inner kernel into a portable C **macrokernel** (handling L1/L2/L3 cache blocking and packing) plus a tiny assembly/intrinsic **microkernel** that computes an $m_R imes n_R$ register tile. Bringing up a new CPU microarchitecture requires implementing only the microkernel and cache-block configuration parameters rather than rewriting every Level-3 routine ([BLIS FAQ](https://github.com/flame/blis/blob/master/docs/FAQ.md)).
- **Generalized Matrix Storage & Mixed-Datatype `gemm`**: Unlike traditional Fortran BLAS (which assumes unit-stride column-major storage), BLIS's native C object and typed APIs accept independent **row stride (`rs`) and column stride (`cs`)** per operand, enabling zero-copy execution over row-major, column-major, transposed, and strided tensor slices. Native `gemm` also supports mixed-datatype computation with minimal performance penalty ([BLIS FAQ](https://github.com/flame/blis/blob/master/docs/FAQ.md)).
- **`1m` Complex Method**: Instead of maintaining separate complex-domain assembly kernels, BLIS packs complex matrices so real-domain microkernels execute complex Level-3 BLAS at near-peak efficiency.
- **Multithreading & Control-Tree Parallelism**: BLIS supports symmetric multicore parallelism via **OpenMP** or **POSIX threads (`pthreads`)**, deriving internal thread-safety unconditionally from pthreads ([BLIS FAQ](https://github.com/flame/blis/blob/master/docs/FAQ.md)). Runtime thread counts can be bounded via `BLIS_NUM_THREADS` (e.g., `BLIS_NUM_THREADS=8`, [MSU ICER](https://docs.icer.msu.edu/Using_BLAS_and_FlexiBLAS_to_speed_up_linear_algebra_operations/)) or per-call control trees—mitigating thread-pool oversubscription inside multi-tenant hosts.
- **Upstream `flame/blis` vs. AMD `amd/blis` (AOCL-BLIS)**: AMD maintains its own downstream fork (`github.com/amd/blis`, packaged as AOCL-BLIS alongside AOCL-libFLAME) adding Zen-specific tuning and **AOCL Dynamic** thread-count scaling ([AMD AOCL User Guide](https://www.amd.com/content/dam/amd/en/documents/developer/version-4-2-documents/aocl/aocl-4-2-user-guide.pdf)). Support and bug triage for AMD's fork route to AMD's AOCL group rather than upstream FLAME ([BLIS FAQ](https://github.com/flame/blis/blob/master/docs/FAQ.md)).

## 3. Comparative Matrix: `flame/blis` vs. `amd/blis` vs. OpenBLAS vs. Pure-Rust `faer`

| Dimension                 | Upstream `flame/blis`                                              | AMD `amd/blis` (AOCL-BLIS)                               | OpenBLAS (`0.3.33`)                                           | Pure-Rust `faer` (`faer-rs`)                                      |
| :------------------------ | :----------------------------------------------------------------- | :------------------------------------------------------- | :------------------------------------------------------------ | :---------------------------------------------------------------- |
| **Core Architecture**     | Portable C macrokernel + single ISA microkernel                    | Upstream BLIS fork + AMD Zen microkernels & AOCL Dynamic | Hand-tuned per-operation GotoBLAS2 kernels (`DYNAMIC_ARCH=1`) | Pure Rust + `pulp` runtime SIMD (zero C/Fortran FFI)              |
| **Strides & Mixed Types** | Native general `(rs, cs)` strides + mixed-datatype `gemm`          | Inherits BLIS general strides + AMD extensions           | Unit-stride column-major (CBLAS row-major wrapper)            | Native Rust strided matrix views (`MatRef`/`MatMut`)              |
| **LAPACK Coverage**       | BLAS only (pair with `libflame` or Reference LAPACK)               | Pair with `AOCL-libFLAME`                                | Bundled BLAS + LAPACK in single `.so`                         | Native dense/sparse factorizations in Rust                        |
| **Runtime Switching**     | Via **FlexiBLAS** (`FLEXIBLAS=BLIS`) on Linux                      | Via FlexiBLAS or `LD_PRELOAD`/rpath on Linux             | Via FlexiBLAS (`FLEXIBLAS=OpenBLAS`) or system alternatives   | Compile-time Rust crate (no C-ABI swap needed)                    |
| **Cross-Platform / Wasm** | Linux/macOS/Windows (Clang/LLVM); C cross-compile for Wasm/Android | x86-64 AMD Linux/Windows focus                           | Heavy C/Fortran cross-compile; Android 16 KB ELF alignment    | Native `cargo` build for Linux, macOS, Windows, Android, `wasm32` |

## 4. FlexiBLAS Packaging, Trade-Offs & Production Failure Modes

1. **FlexiBLAS Single-Shared-Library Constraint (Verified)**: [FlexiBLAS](https://documentation.its.umich.edu/arc-software/flexiblas) lets Linux applications link once against `-lflexiblas` and swap backends at runtime (`FLEXIBLAS=BLIS`, `FLEXIBLAS=OpenBLAS`, `FLEXIBLAS=NETLIB`, or `flexiblas set ...`). However, the [SciPy v1.17.0 Manual](https://docs.scipy.org/doc/scipy-1.17.0/dev/contributor/debugging_linalg_issues.html) explicitly warns that **local builds of BLIS with FlexiBLAS are fragile** because FlexiBLAS expects a single shared library providing _both_ BLAS and LAPACK symbols, whereas BLIS provides only BLAS (requiring fragile pairing with separate `liblapack` or `libflame`).
2. **FlexiBLAS Platform Gaps (Verified)**: FlexiBLAS does **not** support Windows or updated macOS Accelerate (`NEWLAPACK` symbols), and Fedora is the only major Linux distro shipping FlexiBLAS by default ([SciPy v1.17.0 Manual](https://docs.scipy.org/doc/scipy-1.17.0/dev/contributor/debugging_linalg_issues.html)).
3. **Silent Netlib Fallback**: If `FLEXIBLAS=<BACKEND>` points to a backend whose shared library is not loaded or resolvable, FlexiBLAS silently falls back to the slow reference Netlib BLAS implementation ([MSU ICER](https://docs.icer.msu.edu/Using_BLAS_and_FlexiBLAS_to_speed_up_linear_algebra_operations/)). Always assert `flexiblas current` and `ldd` in CI/job scripts.
4. **Thread Oversubscription & `BLIS_NUM_THREADS`**: Mixing multithreaded BLIS (`OpenMP`/`pthreads`) inside an outer Rayon, Tokio, or Slurm worker pool causes CPU thrashing; pin `BLIS_NUM_THREADS=1` (or match allocated cores) when outer parallelism is active.
5. **LP64 vs. ILP64 ABI Mismatch**: As detailed in [`openblas-faer-blas-lapack-simd-abi.md`](openblas-faer-blas-lapack-simd-abi.md), linking an LP64 caller against an ILP64 BLIS build corrupts matrix dimensions silently.

## 5. Cross-Platform, WebAssembly & Android Implications

- **WebAssembly**: BLIS's C99 reference configuration (`generic` kernel) can be compiled to `wasm32` via Clang/Emscripten, but loses architecture-specific SIMD microkernels unless Wasm SIMD128 kernels are authored—making pure-Rust **`faer`** (`pulp` Wasm32 SIMD) strictly superior for browser/edge linear algebra.
- **Android**: Shipping `libblis.so` in an APK/AAB requires NDK cross-compilation for `arm64-v8a` plus 16 KB ELF page alignment and explicit `pthreads` thread capping (`BLIS_NUM_THREADS=1` or `2` to respect big.LITTLE thermal budgets).
- **AMD Threadripper Homelab Nodes**: On bare-metal AMD Zen 4/5 hosts, **`amd/blis` (AOCL-BLIS)** paired with `AOCL-libFLAME` (or Nixpkgs BLIS + FlexiBLAS on Linux) is the strongest native C-ABI BLAS option for Python/C/C++ scientific workloads, while **`faer`** avoids C-ABI linking altogether for Rust services.

## 6. Evidence Hygiene: Verified Facts vs. Claims vs. Speculation

- **Verified Facts (Primary Docs)**:
  - BLIS isolates performance-critical code into a single-loop microkernel, uses 3-clause BSD, supports general strides, mixed-datatype `gemm`, OpenMP/pthreads parallelism, and BLAS compatibility ([BLIS FAQ](https://github.com/flame/blis/blob/master/docs/FAQ.md)).
  - AMD maintains `github.com/amd/blis` (AOCL-BLIS) with `BLIS_NUM_THREADS` and AOCL Dynamic ([AMD AOCL User Guide](https://www.amd.com/content/dam/amd/en/documents/developer/version-4-2-documents/aocl/aocl-4-2-user-guide.pdf)).
  - FlexiBLAS (`3.5.0`) supports runtime switching via `FLEXIBLAS=` and `flexiblas set`, lacks Windows and macOS `NEWLAPACK` Accelerate support, and is fragile with standalone BLIS builds that lack bundled LAPACK symbols ([SciPy v1.17.0 Manual](https://docs.scipy.org/doc/scipy-1.17.0/dev/contributor/debugging_linalg_issues.html), [U-M ARC FlexiBLAS](https://documentation.its.umich.edu/arc-software/flexiblas)).
- **Vendor / Maintainer Claims**:
  - BLIS maintainers describe the framework as delivering "high performance while remaining very portable" with minimal performance impact for mixed-datatype `gemm`; exact Zen 4/5 vs. OpenBLAS 0.3.33 vs. `faer` speedups depend on matrix shape, batching, and cache residency.
- **Speculation / Open Engineering Hypotheses**:
  - For `developing-today/code` Nixpkgs devshells on Linux, packaging BLIS behind FlexiBLAS is useful for Python/NumPy/SciPy benchmarking on Threadripper nodes, whereas Rust/Zig/Roc binaries will likely see lower maintenance cost and zero ABI bugs by using `faer` (or `glam`/`nalgebra` for small graphics transforms).

## 7. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id`**: Avoid linking native C/Fortran BLAS (`libblis.so`) into `id` Rust crates; use pure-Rust `faer` (or lightweight SIMD crates) if vector/matrix ops are ever needed, preserving single-binary static/Wasm/Android portability.
- **Roc**: Roc host platforms and ROC Arcade physics/graphics use small fixed-size transforms (`2x2`–`4x4`) where BLIS/OpenBLAS call overhead dominates; keep small-matrix math in pure Roc/Rust (`glam`) rather than BLAS.
- **Launchpad**: If Launchpad packages Python/C++ ML or scientific tools for Linux, expose FlexiBLAS backend selection (`FLEXIBLAS=BLIS` / `OpenBLAS`) in Nix/container manifests while asserting `flexiblas current` in health checks to catch silent Netlib fallback.
- **Super**: On AMD Threadripper homelab nodes running local numerical or embedding workloads, benchmark **`amd/blis` (AOCL-BLIS)** vs. OpenBLAS `0.3.33` vs. `faer` with `BLIS_NUM_THREADS` pinned to physical cores.
- **Fleet**: Standardize container/Slurm/Kubernetes job env templates to export `BLIS_NUM_THREADS=1` alongside `OPENBLAS_NUM_THREADS=1` and `OMP_NUM_THREADS=1` for multi-worker services to prevent silent CPU oversubscription across Fleet nodes.
