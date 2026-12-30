# `divan` & CodSpeed (2025–Dec 2026): Ergonomic Rust Benchmarking, CPU Instrumentation vs. Walltime & CI Regression Gating

- **Slug**: `divan-and-codspeed-2025-2026`
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Batch**: `lane3-b047` (`research-library-lane3-b047-v1`)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [`divan` & CodSpeed vs. `gungraun` for `id`, `fleet` & PGO CI Gates](./divan-and-codspeed-vs-gungraun-for-id-fleet-and-pgo-ci-gates-2026.md)
  - [`gungraun` (`0.18`–`0.19`, 2025–2026): Deterministic Valgrind/Callgrind & Linux `perf`](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)
  - [`cargo-pgo` & LLVM BOLT for Rust (2025–2026)](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md)

## 1. Executive Summary & 2025–2026 Workflow

Modern Rust performance engineering increasingly splits **authoring ergonomics** from **CI measurement stability**. **`divan`** provides low-boilerplate, attribute-driven Rust micro-benchmarking (`#[divan::bench]`, generic type/const matrices, thread scaling, and allocation counting), while **CodSpeed** (`cargo-codspeed` + `codspeed-divan-compat`) runs those exact same benchmarks in CI under either **deterministic CPU instrumentation** (simulated instruction/cache cycles immune to cloud runner jitter) or **walltime mode** (`cargo codspeed build -m walltime && cargo codspeed run -m walltime`) ([CodSpeed EuroRust 2025 Workshop](https://github.com/CodSpeedHQ/eurorust-2025-workshop), [CodSpeed Blog](https://codspeed.io/blog)).

## 2. Core Architecture & CI Measurement Modes

- **Single Benchmark Suite, Dual Execution**: Teams write idiomatic `divan` benchmarks locally (`cargo bench --bench bfs`), and swap in CodSpeed's compatibility layer in CI so PRs automatically generate flamegraphs and regression diffs without maintaining two benchmark harnesses ([CodSpeed EuroRust 2025 Workshop](https://github.com/CodSpeedHQ/eurorust-2025-workshop)).
- **CPU Instrumentation vs. Walltime**:
  - **CPU Instrumentation**: Executes under Valgrind/cache simulation to produce sub-1% noise repeatable scores on multi-tenant GitHub Actions VMs, catching algorithmic, allocation, and cache-miss regressions reliably.
  - **Walltime Mode**: Runs on isolated/dedicated hardware to capture real microarchitectural effects (SIMD throughput, branch predictor behavior, I/O, multi-threaded contention, and PGO/BOLT binary layout gains) that instruction simulation cannot see.
- **2026 Runner Variance Findings**: CodSpeed's engineering blog documented subtle cloud-CI pitfalls — including _Why glibc is faster on some GitHub Actions Runners_ (Mar 3, 2026) and _Benchmarks in CI: Escaping the Cloud Chaos_ (Jul 30, 2025) — explaining why naive wall-clock benchmarks on shared runners produce false positives/negatives ([CodSpeed Blog](https://codspeed.io/blog)).

## 3. Trade-Offs & Failure Modes

1. **Simulation Blind Spots**: Valgrind-based CPU instrumentation cannot accurately evaluate SIMD micro-op fusion, hardware prefetchers, real lock contention across cores, or LLVM BOLT / PGO code-layout speedups — requiring `walltime` or dedicated bare-metal runs for low-level tuning.
2. **Hosted SaaS vs. Self-Hosted**: CodSpeed's full PR dashboard, historical trends, and `p99.chat` AI profiling ([`p99.chat` Changelog](https://codspeed.io/changelog/2025-06-05-introducing-p99)) are hosted SaaS (free for OSS, paid for private repos), whereas **`gungraun`** (formerly `iai-callgrind`) runs 100% locally/self-hosted in GitHub Actions or homelab runners with zero external service dependency.
3. **Micro-Benchmark Overfitting**: Fast micro-benchmarks can miss macro-level tail latency and allocation churn unless paired with representative end-to-end workloads.

## 4. Concrete Relevance to `developing-today/code`

- **`id` / `fleet` / Roc Host Crates**: Author Rust benchmarks with **`divan`** for fast local iteration, gate every PR deterministically with self-hosted **`gungraun`** (or CodSpeed CPU instrumentation for OSS repos), and validate release-only **`cargo-pgo` / BOLT** builds using wall-clock runs on dedicated Threadripper homelab hardware.

## 5. Primary Citations

- [CodSpeed — EuroRust 2025 Rust Benchmarking Workshop (`divan` + `cargo-codspeed`)](https://github.com/CodSpeedHQ/eurorust-2025-workshop)
- [CodSpeed Performance Engineering Blog (2025–Dec 2026)](https://codspeed.io/blog)
- [CodSpeed Changelog — `p99.chat` CPU Instrumentation & Flamegraphs](https://codspeed.io/changelog/2025-06-05-introducing-p99)
