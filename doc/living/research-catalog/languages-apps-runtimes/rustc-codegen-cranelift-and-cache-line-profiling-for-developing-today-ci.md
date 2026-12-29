---
slug: rustc-codegen-cranelift-and-cache-line-profiling-for-developing-today-ci
title: "Evaluating rustc_codegen_cranelift Dev Profiles & 64B/128B Struct-Size Gates in developing-today/code"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026.md
---

# Evaluating `rustc_codegen_cranelift` Dev Profiles & `64B`/`128B` Struct-Size Gates in `developing-today/code`

## Starter Summary

Applies [2026 `rustc` cache-line (`64B`) and LLVM `memcpy` (`128B`) optimizations plus `rustc_codegen_cranelift`/`rustc_codegen_gcc` progress](rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026.md) to local dev velocity and hot-path structs in `developing-today/code`.

## Key Questions for `r2` Promotion

1. **Local Dev Build Speed**: Measure `cargo check` / `cargo test` wall-time savings using `rustc_codegen_cranelift` on workspace crates.
2. **Static Size Assertions**: Add compile-time `const _: () = assert!(size_of::<T>() <= 64);` guards on hot message/frame structs in `id` and `ROC Arcade`.

## Primary Citations

- [Nicholas Nethercote — Speeding Up `rustc` (Jul 31, 2026)](https://nnethercote.github.io/2026/07/31/how-to-speed-up-the-rust-compiler-in-july-2026.html)
