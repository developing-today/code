# `divan` & CodSpeed vs. `gungraun` for `id`, `fleet` & PGO CI Gates

- **Slug**: `divan-codspeed-vs-gungraun-starter`
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Batch**: `lane3-b047` (`research-library-lane3-b047-v1`)
- **Status**: `r2` (Deep Research Article — Promoted from `r1` Starter Synthesis)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [`divan` & CodSpeed (2025–Dec 2026) Deep Dive](./divan-and-codspeed-2025-2026-rust-benchmarking-cpu-instrumentation-walltime-and-ci-noise-2026.md)
  - [`gungraun` (`0.18`–`0.19`, 2025–2026) Deep Dive](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)
  - [`cargo-pgo` & BOLT Release Pipeline with `gungraun` Gates](./cargo-pgo-and-bolt-release-pipeline-with-gungraun-gates-for-id-and-fleet-2026.md)
  - [`Gungraun 0.19` CI Instruction-Count & `DHAT` Regression Gate for `id` and `Roc`](./gungraun-ci-instruction-count-regression-gate-for-id-and-roc.md)

## Executive Summary

Selecting a Rust benchmarking stack in late 2026 is no longer a binary choice between noisy wall-clock micro-benchmarks and rigid Valgrind harnesses. **`divan`** has emerged as the ergonomic authoring front-end (`#[divan::bench]`, generic type/const matrices, thread scaling, and allocation counting on stable Rust), while **CodSpeed** (`cargo-codspeed` + `codspeed-divan-compat >= 2.8.0`) and **`gungraun 0.19`** (formerly `iai-callgrind`, `0.19.4`) solve the CI execution and regression-gating layer in complementary ways ([CodSpeed Rust Guide](https://codspeed.io/docs/guides/how-to-benchmark-rust-with-divan), [CodSpeed Instruments](https://codspeed.io/docs/instruments), [Gungraun Releases](https://github.com/gungraun/gungraun/releases)). For `developing-today/code`, the optimal architecture combines **`divan`** for fast developer-loop authoring, **self-hosted `gungraun 0.19`** (`Callgrind` + `DHAT` on shared CI runners, Linux `perf` on dedicated Threadripper nodes) for zero-SaaS private/monorepo PR gates, and **CodSpeed** (`--mode simulation`, `--mode memory`, or bare-metal `--mode walltime`) selectively for public OSS crates where turnkey PR flamegraphs justify external SaaS integration.

## Architecture & Measurement Mechanics

### 1. Authoring Layer: `divan` + Drop-In CodSpeed Compatibility

- **Ergonomic Suite Design**: `divan` discovers benchmarks automatically via `divan::main()` and `#[divan::bench]`, supports parameterized `args`, generic `types`/`consts`, multi-threaded scaling, and built-in allocation counters without requiring nightly Rust ([CodSpeed `divan` Guide](https://codspeed.io/docs/guides/how-to-benchmark-rust-with-divan)).
- **Single-Source Dual Execution**: Replacing `divan` in `Cargo.toml` via `cargo add --dev codspeed-divan-compat --rename divan` lets the exact same benchmark source run locally under standard `cargo bench` and in CI under `cargo-codspeed` (`CodSpeedHQ/action@v5`) without maintaining parallel suites ([CodSpeed Rust Docs](https://codspeed.io/docs/benchmarks/rust)).

### 2. CI Execution Instruments: CodSpeed vs. `gungraun 0.19`

CodSpeed splits measurement into three explicit instruments selected via `--mode` / `-m` ([CodSpeed Instruments](https://codspeed.io/docs/instruments)):

- **CPU Simulation (`--mode simulation`)**: Runs once under Valgrind/cache simulation on standard `ubuntu-latest` runners, achieving `<1%` variance at `$0` compute credits across all plans.
- **Memory (`--mode memory`)**: Uses eBPF heap and peak RSS tracking on `ubuntu-latest` (`$0` credits) to catch allocation regressions and leaks in single-threaded code (concurrent allocations can vary between runs).
- **Walltime (`--mode walltime`)**: Executes on CodSpeed-managed bare-metal Macro Runners (`x86_64` Ryzen 9950X `<0.5%` noise; `arm64` `<1%` noise; `$0.032–$0.064/min` with `$50/mo` free Hobby credits, or `$0` locally) with automated flamegraph profiling ([CodSpeed Walltime Docs](https://codspeed.io/docs/instruments/walltime)).

By contrast, **`gungraun 0.19`** (`0.19.4`, July 10, 2026) is 100% self-hosted and open-source (Apache-2.0/MIT), combining **Valgrind `Callgrind`**, **`DHAT`** heap profiling, and first-class **Linux `perf`** hardware counters under a unified `v7` JSON summary schema with `Soft`/`Hard` `ToolRegression` thresholds ([Gungraun Releases](https://github.com/gungraun/gungraun/releases)).

## Head-to-Head CI Benchmarking Decision Matrix

| Tool / Mode                              | Measurement Mechanism                        | Self-Hosted / Cost                               | Sees PGO/BOLT, SIMD & Async I/O?            | Best Role in `developing-today/code`                           |
| :--------------------------------------- | :------------------------------------------- | :----------------------------------------------- | :------------------------------------------ | :------------------------------------------------------------- |
| **`divan` (local)**                      | Wall-clock + allocation counts               | 100% local (MIT/Apache-2.0)                      | Yes (on quiet local box)                    | Everyday developer micro-benchmark authoring                   |
| **CodSpeed `simulation`**                | Valgrind CPU/cache simulation                | SaaS (free OSS, paid private; `$0` credits)      | No (simulated cache/instructions)           | Turnkey OSS PR flamegraphs on shared GitHub runners            |
| **CodSpeed `memory`**                    | eBPF heap & peak RSS                         | SaaS (free OSS, paid private; `$0` credits)      | Heap/RSS only (no SIMD/BOLT)                | Automated OSS allocation-churn PR checks                       |
| **CodSpeed `walltime`**                  | Bare-metal Ryzen 9950X / `arm64`             | Managed SaaS (`$0.032–$0.064/min`) or local `$0` | Yes (AVX-512, PGO/BOLT, async I/O, threads) | Hosted wall-clock + flamegraph validation for OSS releases     |
| **`gungraun 0.19` (`Callgrind`/`DHAT`)** | Valgrind `Ir` + `DHAT` heap blocks           | 100% self-hosted (Nix-pinnable)                  | No (instruction/cache model)                | Zero-SaaS deterministic PR gate for private & monorepo CI      |
| **`gungraun 0.19` (Linux `perf`)**       | Hardware PMU counters (`cycles`, `branches`) | 100% self-hosted (dedicated Linux HW)            | Yes (real silicon, PGO/BOLT, SIMD)          | Self-hosted Threadripper validation of PGO/BOLT release builds |

## Trade-offs, Failure Modes & PGO/BOLT Verification Pitfalls

1. **Simulation Cannot Validate PGO or LLVM BOLT**: Both CodSpeed `--mode simulation` and `gungraun` `Callgrind` execute inside a simulated cache/instruction model that does not model out-of-order execution, hardware prefetchers, AVX-512/NEON vector ports, or real I-cache/BTB layout gains from `cargo-pgo` and `llvm-bolt`. Using `Ir`-only simulation to gate a PGO/BOLT release pipeline can falsely reject real 10%–20% wall-clock wins (because branchless or unrolled hot paths often retire slightly _more_ instructions). Always validate PGO/BOLT binaries with **`gungraun 0.19` Linux `perf`** or **bare-metal walltime** runs on dedicated hardware (see [`cargo-pgo` & BOLT Release Pipeline](./cargo-pgo-and-bolt-release-pipeline-with-gungraun-gates-for-id-and-fleet-2026.md)).
2. **`cargo-codspeed` `build.rustflags` Limitation**: CodSpeed's Rust documentation explicitly notes that due to a Cargo limitation, `cargo-codspeed` does not support `build.rustflags` in `.cargo/config.toml` ([CodSpeed Rust Docs](https://codspeed.io/docs/benchmarks/rust)). Repositories that rely on `.cargo/config.toml` `rustflags` for `target-cpu=native`, custom linkers (`mold`/`lld`), or PGO profile flags must override via `RUSTFLAGS` env vars or separate Cargo profiles.
3. **Async I/O & Multi-Threaded Contention**: Async Rust (`tokio`, `iroh` QUIC streams) depends heavily on syscall latency, epoll/io_uring wakeups, and lock contention. Both CodSpeed's `divan` guide and `gungraun`'s architecture warn that simulated CPU modes misrepresent async I/O—requiring `--mode walltime` or dedicated `perf` runs.
4. **Cross-Platform, Wasm & Android Implications**: Neither Valgrind (`Callgrind`/`DHAT`/`simulation`), eBPF (`--mode memory`), nor Linux `perf` runs natively on macOS, Windows, `wasm32-unknown-unknown`, or Android devices. Developers on macOS/Windows can run `divan` locally or invoke Linux containers (`--valgrind-runner`), while Wasm (`ROC Arcade`) and Android ARM64 targets require benchmarking platform-independent Rust core crates natively on Linux `x86_64`/`aarch64` and pairing with browser/device frame-time profiling.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id` (CRDT / BLAKE3 / `iroh` Sync)**: Keep fast developer benchmarks in `divan` for local iteration; enforce deterministic `gungraun 0.19` (`Callgrind` `Ir` + `DHAT`) on every PR for pure sync/hashing/codec logic; validate `cargo-pgo` + BOLT release binaries and async `iroh` throughput on homelab Threadripper runners via `gungraun 0.19` Linux `perf`.
- **`Fleet` & `Super`**: Private infrastructure crates should standardize on self-hosted `gungraun 0.19` inside Nix `flake.nix` rather than paying per-minute SaaS runner costs or sending private symbols to a third-party dashboard.
- **`Roc` & `Launchpad`**: Use `gungraun` `binary_benchmark!` for deterministic CLI/compiler cold-start regression gates on shared runners, and reserve `divan` for tight inner-loop compiler/runtime micro-benchmarks.

## Epistemic Separation

### Verified Facts

- `codspeed-divan-compat >= 2.8.0` acts as a drop-in `divan` replacement (`cargo add --dev codspeed-divan-compat --rename divan`) run via `cargo-codspeed` or `CodSpeedHQ/action@v5` ([CodSpeed `divan` Guide](https://codspeed.io/docs/guides/how-to-benchmark-rust-with-divan), [CodSpeed Walltime Docs](https://codspeed.io/docs/instruments/walltime)).
- CodSpeed offers three instruments: `--mode simulation` (`<1%` variance, `$0` credits on `ubuntu-latest`), `--mode memory` (eBPF heap/peak RSS, `$0` credits), and `--mode walltime` (bare-metal Ryzen 9950X `<0.5%` / `arm64` `<1%`, `$0.032–$0.064/min` with `$50/mo` free Hobby credits; `$0` local) ([CodSpeed Instruments](https://codspeed.io/docs/instruments)).
- `cargo-codspeed` currently does not support `build.rustflags` in `.cargo/config.toml` ([CodSpeed Rust Docs](https://codspeed.io/docs/benchmarks/rust)).
- `gungraun 0.19` (`0.19.4`, July 10, 2026) supports `Callgrind`, `DHAT`, and first-class Linux `perf` with `v7` JSON summaries and `Soft`/`Hard` `ToolRegression` thresholds ([Gungraun Releases](https://github.com/gungraun/gungraun/releases)).

### Vendor Claims

- CodSpeed reports sub-0.5% walltime noise on its managed Ryzen 9950X Macro Runners and automated root-cause flamegraph diffs across PRs ([CodSpeed Instruments](https://codspeed.io/docs/instruments), [CodSpeed Walltime Docs](https://codspeed.io/docs/instruments/walltime)).

### Speculation & Open Questions

- Whether sharing a single benchmark module between `divan` (local) and `gungraun` (CI) via thin shared workload functions in a workspace `bench-core` crate avoids duplicate maintenance cleanly in `developing-today/code` should be validated on one `id` crate before rolling out monorepo-wide.

## Primary Citations

- [CodSpeed Docs — How to Benchmark Rust with `divan`](https://codspeed.io/docs/guides/how-to-benchmark-rust-with-divan)
- [CodSpeed Docs — Performance Instruments (`simulation`, `memory`, `walltime`)](https://codspeed.io/docs/instruments)
- [CodSpeed Docs — Walltime Instrument Overview](https://codspeed.io/docs/instruments/walltime)
- [CodSpeed Docs — Writing Benchmarks in Rust (`cargo-codspeed`)](https://codspeed.io/docs/benchmarks/rust)
- [CodSpeed — EuroRust 2025 Rust Benchmarking Workshop](https://github.com/CodSpeedHQ/eurorust-2025-workshop)
- [Gungraun — GitHub Releases (`0.18`–`0.19.4`)](https://github.com/gungraun/gungraun/releases)
