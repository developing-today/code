# `cargo-pgo` & BOLT Release Pipeline with `gungraun` Gates for `id` & `fleet`

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b046`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`

## Core Question

How can `developing-today/code` capture **5–20% PGO + 5–10% BOLT speedups** on release binaries (`id`, `fleet`) without slowing down PR CI or overfitting to toy benchmarks?

## Proposed Release-Only Pipeline

1. **Deterministic Training Corpus**: Record a representative `id` reconcile/sync corpus (avoiding synthetic unit tests) and run `cargo pgo build` -> workload -> `cargo pgo optimize` strictly on tagged release builds.
2. **Optional Post-Link BOLT**: On Linux `x86_64`/`aarch64` release runners with `llvm-bolt` + `merge-fdata`, apply `cargo pgo bolt build` -> workload -> `cargo pgo bolt optimize`.
3. **Regression Verification**: Compare baseline vs. PGO+BOLT binaries using **`gungraun`** instruction-count benchmarks to prove net gains before publishing release artifacts.

## Related Research

- Primary deep dive: [`cargo-pgo` & LLVM BOLT for Rust (2025–2026)](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md)
- Companion perf gates: [`gungraun` (`0.18`–`0.19`) Deterministic CI Regression Gates](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md) and [`rustc` 2026 Speedups & Cross-LTO](./rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026.md)
