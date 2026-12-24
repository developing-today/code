# `cargo-pgo` & LLVM BOLT for Rust (2025–2026): Profile-Guided & Post-Link Binary Optimization, Workload Pitfalls & CI Trade-Offs

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b046`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Kobzol/cargo-pgo GitHub Repository & Releases](https://github.com/kobzol/cargo-pgo)
  - [Jakub Beránek (Kobzol) — Optimizing Rust Programs with PGO and BOLT Using `cargo-pgo`](https://kobzol.github.io/rust/cargo/2023/07/28/rust-cargo-pgo.html)
  - [OxidizeConf — The Basics of Profile-Guided Optimization (PGO) in Rust (Aug 17, 2025)](https://jonathan-lalou.sayasoft.fr/2025/08/17/oxidizeconf2024-the-basics-of-profile-guided-optimization-pgo-in-rust/)
  - [Medium Engineering — LTO, PGO & LLVM BOLT Trade-Offs in Rust CI (Jan 21, 2026)](https://medium.com/@trivajay259/the-lto-evangelist-what-a-single-github-user-taught-me-about-optimization-community-and-073eee32c68b)

## Executive Summary

While `rustc` itself ships PGO- and BOLT-optimized across major platforms, most application Rust crates stop at `--release` and Thin/Fat LTO. **`cargo-pgo`** automates both **LLVM Profile-Guided Optimization (PGO)** (`-Cprofile-generate` -> `llvm-profdata` -> `-Cprofile-use`) and **post-link LLVM BOLT** (`llvm-bolt` + `merge-fdata`) behind ergonomic Cargo subcommands. Across production Rust workloads, PGO typically yields **5–20% runtime speedups**, with **BOLT adding 5–10% (up to ~15%)** on top by optimizing instruction-cache and branch layout at the machine-code level—provided teams manage representative workload coverage, multi-process `.profraw` disk growth, and release-only CI budgets.

## Two-Stage Pipeline: PGO + Post-Link BOLT

1. **Stage 1 — `cargo-pgo` Instrumentation & Profile Merge**:
   - `cargo pgo build` automatically injects `--release` and an explicit `--target` triple (preventing Cargo build scripts from being instrumented) while compiling with `-Cprofile-generate=<dir>`.
   - Running representative workloads (`cargo pgo run`, `test`, or `bench`) emits `.profraw` files; `cargo pgo optimize` merges them via `llvm-profdata` and recompiles with `-Cprofile-use`.
2. **Stage 2 — Post-Link LLVM BOLT**:
   - Because `rustc` does not integrate BOLT directly, `cargo pgo bolt build` emits a separate `<bin>-bolt-instrumented` binary; after collecting runtime profiles, `cargo pgo bolt optimize` invokes `merge-fdata` and `llvm-bolt` to reorder hot basic blocks and functions into `<bin>-bolt-optimized`, cutting i-cache misses and branch mispredictions even after Fat LTO + PGO.

## Failure Modes & Operational Trade-Offs

- **Multi-Process Profile Overwrites & Disk Explosion**: By default, instrumented binaries write a single `.profraw` file, causing concurrent child processes to clobber each other's profiles. Setting `LLVM_PROFILE_FILE` with `%p` isolates per-process profiles, but disk usage can explode on fork-heavy workloads (e.g., tens of MB for a single `rustc` profile vs. nearly **60 GiB** for per-process profiles).
- **Unrepresentative Workload Regression**: If the training workload diverges from production traffic (e.g., micro-unit tests instead of real query/sync traces), PGO/BOLT can optimize cold paths and **degrade** real-world latency.
- **CI Cost Containment**: Combining Fat LTO + PGO + BOLT multiplies build times by 3–4x. Keep dev/PR CI on fast profiles (or Cranelift) and gate PGO + BOLT strictly inside release-artifact workflows, verified by deterministic instruction-count regression tests (`gungraun`).

## Relevance to `developing-today/code`

High-CPU binaries in `developing-today/code`—notably **`id` sync/reconcile engines**, **`fleet` proxies/services**, and **compiler/CLI tools**—are prime candidates for a toggleable release-only `cargo-pgo` + BOLT pipeline driven by deterministic replay workloads and gated by `gungraun`.

## Related Research

- Starter synthesis: [`cargo-pgo` & BOLT Release Pipeline with `gungraun` Gates for `id` & `fleet`](./cargo-pgo-and-bolt-release-pipeline-with-gungraun-gates-for-id-and-fleet-2026.md)
- Companion compiler & perf engineering docs: [`rustc` 2026 Speedups, Cross-LTO & Cranelift](./rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026.md) and [`gungraun` (`0.18`–`0.19`) Deterministic CI Regression Gates](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)
