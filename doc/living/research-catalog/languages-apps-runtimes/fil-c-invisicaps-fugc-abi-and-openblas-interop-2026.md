---
title: "Fil-C Memory-Safe LLVM C/C++ Toolchain: InvisiCaps, FUGC, ABI Boundaries & OpenBLAS Interop (2026)"
lane: "languages-apps-runtimes"
batch: "lane3-b062"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
tags:
  - "fil-c"
  - "llvm"
  - "memory-safety"
  - "abi"
  - "openblas"
  - "ffi"
---

# Fil-C Memory-Safe LLVM C/C++ Toolchain: InvisiCaps, FUGC, ABI Boundaries & OpenBLAS Interop (2026)

## Executive Summary

**Fil-C** (`pizlonator/fil-c`, rebased onto Clang/LLVM `20.1.8` and actively updated through December 2026) is a fanatically compatible, memory-safe C and C++ compiler and runtime for **Linux/x86_64** and **Linux/ARM64** ([pizlonator/fil-c](https://github.com/pizlonator/fil-c/), [Fil-C Manifesto](https://github.com/pizlonator/llvm-project-deluge/blob/deluge/Manifesto.md)). Operating under the **GIMSO** ("Garbage In, Memory Safety Out") principle with **no `unsafe` escape hatch**, Fil-C pairs **InvisiCaps** (invisible pointer capabilities preserving standard 64-bit C struct layouts) with **FUGC** (Fil's Unbelievable Garbage Collector) to enforce spatial, temporal, and type safety across legacy C/C++ libraries—including `pthreads`, signal handlers, `mmap`, C++ exceptions (`libunwind`), `setjmp`/`longjmp`, and lock-free atomics.

As upstream C libraries like **OpenBLAS** adopt Fil-C build compatibility ([OpenBLAS 0.3.34–0.3.35 Refresh](./openblas-0334-to-0335-2026-zen5-apple-m-ssyrk-and-llvm-avx512-refresh.md)) and Fil-C expands its companion **`filrustc`**, **`optfil`** (OCaml 5.5.2, Dec 2026), **`cosmo`** static libc++ flavor, and **`pizlix`** distribution, Fil-C becomes an important defensive option for hard-to-rewrite C/C++ FFI dependencies in `id` and `Fleet`.

## Core Architecture: InvisiCaps + FUGC

| Mechanism                           | Design Detail                                                                                                                                                                                                                                                    | Consequence for C/C++ & FFI                                                                                |
| ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| **InvisiCap (Memory Layout)**       | Pointers stored in memory remain standard **64-bit** addresses matching legacy "Yolo-C"; their capabilities live in an **invisible region of the address space** ([Fil-C Manifesto](https://github.com/pizlonator/llvm-project-deluge/blob/deluge/Manifesto.md)) | Preserves C `struct` sizes, ABI offsets, and even `int`/`ptr` unions without source rewrites               |
| **InvisiCap (In-Flight Registers)** | Pointers passed in registers occupy **two registers**: pointer address + capability (lower/upper bounds, special object type info such as functions, and metadata to locate nested capabilities)                                                                 | Every memory access performs a bounds/type check; capabilities cannot be forged via casts or arithmetic    |
| **FUGC (Concurrent GC)**            | Concurrent, real-time, accurate garbage collector that **never suspends threads**; `free()` zeroes the object's capability bounds and redirects pointers to the free singleton                                                                                   | Use-after-free is guaranteed to trap immediately or after collection; calling `free()` becomes optional    |
| **Loader & Toolchain Ecosystem**    | Custom dynamic loader (`ld-fil1-<arch>`), `libpas` allocator integration, `cosmo` static aarch64/x86_64 libc++, `filrustc`, and `pizlix` base OS ([pizlonator/fil-c](https://github.com/pizlonator/fil-c/))                                                      | Whole-system isolation on Linux, plus recent LLVM optimizations (+2.7% on `PizBench9024-X86_64`, Dec 2026) |

## Technical Trade-Offs & Failure Modes

1. **Calling-Convention & ABI Boundary Isolation**: Because Fil-C passes pointers as two registers (address + capability) and uses a dedicated dynamic loader (`ld-fil1-<arch>`), Fil-C object code is **not directly binary-compatible** with standard glibc/musl ("Yolo-C") shared libraries across an unshimmed C ABI boundary. Whole-binary or dedicated-process compilation (or explicit boundary shims, as explored in **`filrustc`**) is required.
2. **Data Races & Signal Handlers**: Even unsynchronized pointer races on non-`_Atomic`/`volatile` pointers produce memory-safe Fil-C panics at worst rather than exploitable corruption. Because Fil-C heap-allocates stack frames/allocations, calling `malloc` inside a signal handler is memory-safe ([Fil-C Manifesto](https://github.com/pizlonator/llvm-project-deluge/blob/deluge/Manifesto.md)).
3. **Platform & Runtime Scope**: Currently limited to **Linux/x86_64 and Linux/ARM64**—not yet targeting Android NDK, macOS, Windows, or WebAssembly. Throughput overhead remains non-zero relative to raw Clang, though continuous LLVM pass tuning (e.g., Dec 2026 `#387` +2.7% on `PizBench9024-X86_64`) steadily narrows the gap.

## Relevance to `id`, `Fleet`, and `Roc`

- **Hardening Legacy C Dependencies (`Fleet` Linux Services)**: For Linux x86_64/ARM64 server workloads that must link C/C++ libraries (compression, codecs, BLAS/OpenBLAS, parsers), Fil-C offers a realistic memory-safe compilation target without rewriting millions of lines of C.
- **Rust FFI Verification Complement**: Pair Fil-C (`filrustc`) evaluation with our existing ELF symbol-versioning and formal verification tracks ([ELF `DT_VERDEF` & Plugin ABI Starter](./elf-verdef-version-script-and-plugin-abi-isolation-for-roc-and-id-starter.md), [Verus vs. Kani & Miri](./verus-vs-kani-and-miri-for-id-fleet-and-roc-runtime-safety-2026.md)). See the paired starter draft: [Fil-C, OpenBLAS & `filrustc` FFI Safety Eval (Starter)](./fil-c-openblas-and-filrustc-ffi-safety-eval-for-id-and-fleet-starter.md).

## References

- [pizlonator/fil-c Repository on GitHub](https://github.com/pizlonator/fil-c/)
- [The Fil-C Manifesto (`Manifesto.md`)](https://github.com/pizlonator/llvm-project-deluge/blob/deluge/Manifesto.md)
- [Why Nobody Made C Memory Safe, Until Now (Filip Pizlo, Dec 2026)](https://www.youtube.com/watch?v=_SGloEchcog)
