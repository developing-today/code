---
title: "Fil-C, OpenBLAS & `filrustc` FFI Safety Evaluation for `id` and `Fleet`"
lane: "languages-apps-runtimes"
batch: "lane3-b062"
status: "r2"
date: "2026-12-29"
refs:
  - "#20785"
---

# Fil-C, OpenBLAS & `filrustc` FFI Safety Evaluation for `id` and `Fleet`

> **Status**: `r2` research article promoted from the `r1` starter draft seeded by [Fil-C Memory-Safe LLVM C/C++ Toolchain (2026)](./fil-c-invisicaps-fugc-abi-and-openblas-interop-2026.md) and paired with [OpenBLAS 0.3.34–0.3.35](./openblas-0334-to-0335-2026-zen5-apple-m-ssyrk-and-llvm-avx512-refresh.md).

## Executive Summary

Compiling untrusted C/C++ parsers, media codecs, and numerical kernels with **Fil-C** (`0.687`, built on **Clang 20.1.8**) eliminates spatial and temporal memory corruption without rewriting upstream C/C++ libraries, using **InvisiCaps** (64-bit-preserving capability pointers) and **FUGC** (Fil's Unbelievable Garbage Collector) ([Fil-C](https://fil-c.org/), [`pizlonator/fil-c`](https://github.com/pizlonator/fil-c/)). However, Fil-C enforces a distinct capability-carrying ABI, a dedicated dynamic loader (`ld-fil1-<arch>`), and its own `glibc` or `musl` runtime. It **cannot** `dlopen` or share an in-process address space with standard host `glibc`/`musl` `.so` plugins, and community bootstrap guidance notes experimental status with roughly **1.5x–4x** CPU overhead ([`orsonteodoro/filc-bootstrap`](https://github.com/orsonteodoro/filc-bootstrap/blob/main/README.md)). For `developing-today/code`, the practical architecture is **process- or container-isolated Fil-C worker binaries** over IPC/sockets rather than in-process FFI linking into `id` or `Fleet` host binaries.

## Evidence Classification

### Verified Facts (Primary Sources)

- **Toolchain & Runtime Footprint**: Fil-C `0.687` (released `2026-10-23`) is built on **Clang 20.1.8** (Apache 2.0) with a BSD 2-clause runtime and ships two standard-library configurations: `musl` (MIT, `pizfix` slice distributions) and `glibc` (LGPL 2.1, `/opt/fil` distributions and Pizlix). It supports threads, atomics, C++ exceptions, POSIX signals, `setjmp`/`longjmp`, `ucontext`, `mmap`/SysV shared memory, and memory-safe inline assembly, and runs real-world C/C++ codebases including CPython, OpenSSH, GNU Emacs, and Wayland ([Fil-C](https://fil-c.org/)).
- **No `unsafe` Escape Hatch**: Fil-C deliberately omits an `unsafe` escape hatch and provides only limited FFI to unsafe native code. The upstream repository also includes `filrustc` and uses a dedicated dynamic linker/loader named **`ld-fil1-<arch>`** ([`pizlonator/fil-c`](https://github.com/pizlonator/fil-c/)).
- **InvisiCaps Pointer & Object Layout**: InvisiCaps targets 64-bit architectures only and preserves `sizeof(T*) == 8` (avoiding 128-bit or 256-bit fat pointers). Pointers in flight carry `(intval, lower)` where the object header stores `upper` and an `aux` word; pointers stored at rest place `intval` in the payload and `lower` in an auxiliary allocation referenced by `aux`. Leaf objects containing no pointers keep `aux == NULL`, reducing memory and GC scan overhead. All heap allocations round up to 16-byte size and alignment; function pointers enforce `upper == lower` (blocking data dereference) with entrypoint validation in `aux`, and atomic pointer operations preserve capability atomicity ([InvisiCaps](https://fil-c.org/invisicaps), [InvisiCaps By Example](https://fil-c.org/invisicaps_by_example)).
- **FUGC Temporal Safety**: FUGC is a parallel, concurrent, on-the-fly, grey-stack, accurate (via `llvm::FilPizlonator`), non-moving garbage collector with no global stop-the-world pauses—using "soft handshakes" (ragged safepoints bounded by thread stack height) and a Dijkstra CAS store barrier with no load barrier. Calling `free()` sets `upper = lower` plus a free bit and repoints the capability to a free singleton, so **use-after-free deterministically traps even after memory reclamation**, double-free always traps, and leaked objects are reclaimed ([FUGC](https://fil-c.org/fugc)).
- **OpenBLAS Interop & Deployment Isolation**: Upstream OpenBLAS releases track Fil-C compatibility work ([`OpenMathLib/OpenBLAS` Releases](https://github.com/OpenMathLib/OpenBLAS/releases)). Production-style Fil-C benchmark deployments package Fil-C binaries inside an isolated rootfs with their own Fil-C loader and libc rather than mixing them with host system libraries ([`basecamp/once-campfire-c`](https://github.com/basecamp/once-campfire-c/blob/master/bench/README.md)).

### Vendor & Community Claims

- Fil-C documentation describes FUGC soft handshakes as eliminating global stop-the-world pauses and keeping pause latency bounded by per-thread stack height ([FUGC](https://fil-c.org/fugc)).
- Community bootstrap documentation cites typical **1.5x–4x** CPU overhead and marks Fil-C as experimental in 2026 ([`orsonteodoro/filc-bootstrap`](https://github.com/orsonteodoro/filc-bootstrap/blob/main/README.md)).

### Speculation & Unverified Local Assumptions

- Exact CPU and RSS overhead of Fil-C + FUGC on `Fleet` C parsers (e.g., image/archive/font decoders) and OpenBLAS BLAS-3 kernels on Linux `x86_64` and `aarch64` has **not** yet been benchmarked locally.
- Whether `filrustc` can compile our Rust workspace crates cleanly without incompatible `unsafe` assembly or `proc-macro` host-target ABI mismatches remains untested locally.

## Process-Isolation Boundaries (`ld-fil1-<arch>`)

Because Fil-C rewrites pointer representation at rest (`aux` allocations), object headers (`upper` + `aux`), and calling conventions (flight pointers carrying `(intval, lower)`), Fil-C binaries **cannot** share an in-process address space with conventional `glibc` or `musl` `.so` libraries:

| Boundary Pattern                                                   | Feasibility      | Mechanism & Constraints                                                                                                                                                                | Recommended Use in `developing-today/code`                                 |
| ------------------------------------------------------------------ | ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| In-process `dlopen()` of standard `.so` from Fil-C (or vice versa) | **Unsupported**  | ABI mismatch between standard 64-bit raw pointers and InvisiCaps `(intval, lower)` + `ld-fil1-<arch>` dynamic loader                                                                   | **Never use**; reject any mixed-ABI dynamic linking                        |
| Separate Fil-C helper process over Unix socket / stdio / gRPC      | **Supported**    | Isolated `/opt/fil` or `pizfix` rootfs with `ld-fil1-<arch>` and FUGC; communicates via serialized byte streams or framed IPC                                                          | **Primary pattern** for untrusted C/C++ parser and codec workers           |
| Dedicated OCI container / systemd slice running Fil-C + OpenBLAS   | **Supported**    | Clean libc/loader separation (matching [`once-campfire-c`](https://github.com/basecamp/once-campfire-c/blob/master/bench/README.md)); enables cgroup RSS caps on FUGC heap             | **Primary pattern** for `Fleet` batch compute and isolated ingress parsers |
| `filrustc` unified Fil-C + Rust binary                             | **Experimental** | Avoids cross-process IPC when both Rust and C dependencies compile under the Fil-C ABI, but sacrifices ecosystem crate compatibility where raw assembly or unsafe host FFI is required | **Evaluate only** on small, self-contained parser/shim binaries            |

## Benchmark & Evaluation Plan (Answering Open Design Question #1)

Before adopting Fil-C in production services, run a reproducible Linux `x86_64` and `aarch64` harness comparing standard Clang 20 (`-O2`) vs. Fil-C `0.687` (`musl`/`pizfix` and `glibc`/`/opt/fil`):

1. **Parser Workload (Untrusted Input)**: Parse a corpus of malformed and valid media/archive inputs (e.g., PNG/WebP/zstd/tar headers) measuring throughput (MB/s), p99 latency, and peak RSS under FUGC concurrent collection. Verify deterministic trap behavior on synthetic out-of-bounds and use-after-free test cases.
2. **Numerical Workload (OpenBLAS)**: Run representative `SGEMM`/`DGEMM`/`SSYRK` sizes (matching [OpenBLAS 0.3.34–0.3.35](./openblas-0334-to-0335-2026-zen5-apple-m-ssyrk-and-llvm-avx512-refresh.md)) to quantify how much of the 1.5x–4x general overhead amortizes or amplifies in tight numerical loops and whether hand-tuned assembly kernels bypass or conflict with Fil-C's memory-safe inline assembly rules.
3. **RSS & Handshake Budget**: Measure steady-state RSS delta from 16-byte allocation rounding plus `aux` pointer tables on pointer-dense ASTs vs. leaf byte buffers (where `aux == NULL`).

## Concrete Relevance to `developing-today/code`

- **`id`**: Keep core `id` Rust binaries on standard `rustc` + Nix toolchains. If `id` ingests untrusted external media/document blobs requiring C/C++ decoders, invoke a **Fil-C sidecar subprocess** over bounded stdin/stdout or Unix socket IPC rather than linking C libraries in-process.
- **Roc**: Roc host platforms rely on C ABI boundaries for host-provided effects. Do **not** mix Fil-C objects into standard Roc native hosts; instead, evaluate Fil-C only if building a dedicated memory-safe C host binary compiled end-to-end with Fil-C (`ld-fil1-<arch>`).
- **Launchpad**: Launchpad's edge-first Workers/DO architecture cannot run native Fil-C ELF binaries directly, but Launchpad Containers (Linux OCI images) can run Fil-C-compiled untrusted-input parser workers with zero host-libc collision.
- **Super**: Super's orchestration and policy layers can treat Fil-C worker images as a hardened sandbox tier for untrusted C/C++ format conversion or verification jobs, enforcing cgroup memory caps to bound FUGC heap growth.
- **Fleet**: Primary beneficiary. High-exposure Linux `x86_64`/`aarch64` `Fleet` services that run legacy C/C++ parsers or isolated OpenBLAS microservices can deploy Fil-C binaries in dedicated rootfs/container units, trading measured 1.5x–4x CPU overhead for deterministic spatial/temporal memory-safety traps without an `unsafe` escape hatch.

## Primary Sources

- [Fil-C Homepage](https://fil-c.org/)
- [Fil-C InvisiCaps Architecture](https://fil-c.org/invisicaps)
- [Fil-C InvisiCaps By Example](https://fil-c.org/invisicaps_by_example)
- [FUGC: Fil's Unbelievable Garbage Collector](https://fil-c.org/fugc)
- [`pizlonator/fil-c` GitHub Repository](https://github.com/pizlonator/fil-c/)
- [`OpenMathLib/OpenBLAS` Releases](https://github.com/OpenMathLib/OpenBLAS/releases)
- [`orsonteodoro/filc-bootstrap` README](https://github.com/orsonteodoro/filc-bootstrap/blob/main/README.md)
- [`basecamp/once-campfire-c` Benchmark README](https://github.com/basecamp/once-campfire-c/blob/master/bench/README.md)
