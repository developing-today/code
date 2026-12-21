# BLIS (`flame/blis`) — Portable Layered GEMM Microkernel Framework

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `software-tool`
- **Lane:** `lane3-languages-apps-runtimes`
- **Tracking Issue(s):** `#20785` (Research Epic)
- **Related Entries:** [`openblas-faer-blas-lapack-simd-abi.md`](openblas-faer-blas-lapack-simd-abi.md), [`rust-faer-pure-rust-linear-algebra.md`](rust-faer-pure-rust-linear-algebra.md), [`latency-ladder.md`](../crosscutting/latency-ladder.md)
- **Last Researched:** `2026-12-21`
- **Next Refresh:** `2027-01-21`

## 1. Overview

**BLIS** (BLAS-like Library Instantiation Software) is a portable C framework from the FLAME project (UT Austin) that refactors the GotoBLAS cache-blocking algorithm into a portable C loop nest over a single minimal architecture-specific **microkernel**, enabling rapid bring-up of high-performance Level-2 and Level-3 BLAS operations on new ISAs ([BLIS GitHub](https://github.com/flame/blis), [SC13 BLIS Paper](https://www.cs.utexas.edu/~flame/pubs/sc13.pdf)).

## 2. Key Technical Highlights (Initial Extraction)

- **Microkernel Isolation:** Rather than hand-coding large assembly inner kernels per operation as in GotoBLAS/OpenBLAS, BLIS expresses all Level-3 BLAS (GEMM, SYMM, TRMM, TRSM, etc.) atop one small microkernel, reducing assembly maintenance and improving instruction-cache locality.
- **Generalized Strides:** Native BLIS APIs accept arbitrary row and column strides per operand, enabling zero-copy mixing of row-major, column-major, and tensor-slice layouts.
- **`1m` Complex Method:** Synthesizes high-performance complex Level-3 BLAS using only real-domain microkernels.
- **Per-Call Multithreading Control:** Exposes thread-specific control trees (OpenMP, pthreads, or HPX) and per-call runtime parallelism controls to mitigate thread-pool oversubscription in multi-tenant hosts.

## 3. Open Research Questions for Dedicated Run

- Compare BLIS (`amd/blis` AOCL fork vs. upstream `flame/blis`) against OpenBLAS 0.3.33 and `faer` on AMD Zen 4/5 and Arm Neoverse/Apple Silicon.
- Audit FlexiBLAS + BLIS integration in Nixpkgs and C-ABI packaging trade-offs for Rust/Zig consumers.
