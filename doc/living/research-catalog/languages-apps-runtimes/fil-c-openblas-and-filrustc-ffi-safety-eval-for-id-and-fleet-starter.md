---
title: "Fil-C, OpenBLAS & `filrustc` FFI Safety Evaluation for `id` and `Fleet` (Starter)"
lane: "languages-apps-runtimes"
batch: "lane3-b062"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
---

# Fil-C, OpenBLAS & `filrustc` FFI Safety Evaluation for `id` and `Fleet` (Starter)

> **Status**: `r1` starter draft seeded from [Fil-C Memory-Safe LLVM C/C++ Toolchain (2026)](./fil-c-invisicaps-fugc-abi-and-openblas-interop-2026.md).

## Goal
Assess whether compiling high-risk C/C++ dependencies (such as parsers, codecs, and OpenBLAS) with **Fil-C** (`InvisiCaps` + `FUGC`) or bridging Rust via **`filrustc`** is practical for Linux x86_64/ARM64 `Fleet` services alongside [OpenBLAS 0.3.34–0.3.35](./openblas-0334-to-0335-2026-zen5-apple-m-ssyrk-and-llvm-avx512-refresh.md).

## Open Design Questions
- Measure CPU and RSS overhead of Fil-C + FUGC on a representative C parser / OpenBLAS workload on Linux x86_64 and ARM64.
- Document process-isolation boundaries (`ld-fil1-<arch>`) where Fil-C binaries cannot share an address space with standard glibc/musl `.so` plugins.
