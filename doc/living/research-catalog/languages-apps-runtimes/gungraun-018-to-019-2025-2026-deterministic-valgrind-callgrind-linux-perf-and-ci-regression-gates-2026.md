# Gungraun (`0.18`–`0.19`, formerly `iai-callgrind`, 2025–2026): Deterministic Valgrind + Linux `perf` CI Regression Benchmarking for Rust

- **Status**: `r2` (Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [gungraun-ci-instruction-count-regression-gate-for-id-and-roc.md](./gungraun-ci-instruction-count-regression-gate-for-id-and-roc.md)
  - [../software-tools/linux-rust-profiling-samply-perf-bolt-pgo.md](../software-tools/linux-rust-profiling-samply-perf-bolt-pgo.md)
  - [rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md](./rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md)

## 1. Architecture & Why It Exists

Wall-clock microbenchmarks (`criterion`, `divan`, `hyperfine`) suffer from high variance on shared CI runners (CPU frequency scaling, noisy neighbors, thermal throttling), making automated `1%–5%` regression gates noisy and flaky. **Gungraun** (Apache-2.0 / MIT, renamed from **`iai-callgrind`**, originally forked from Brook Heisler's `iai`) solves this with **one-shot, deterministic instrumentation** on **stable Rust** ([Gungraun GitHub](https://github.com/gungraun/gungraun); [NomicFoundation/slang#1690](https://github.com/NomicFoundation/slang/issues/1690)).

- **Unified Valgrind + Linux `perf` Harness**: Gungraun integrates **Callgrind** (instruction fetches `Ir`, L1/LL cache simulation, estimated cycles), **Cachegrind**, **DHAT** (heap allocation profiling), **Memcheck**, **Massif**, and—as of **`0.19`**—**Linux `perf`** (real hardware CPU cycles and counters) under a single Rust benchmark macro API (`library_benchmark!`, `binary_benchmark!`, `library_benchmark_group!`, `binary_benchmark_group!`, `main!`) ([Gungraun GitHub](https://github.com/gungraun/gungraun); [Gungraun Releases](https://github.com/gungraun/gungraun/releases)).
- **Async, Multi-Threaded & Multi-Process Support**: Supports both library microbenchmarks and full binary/CLI benchmarks, including async runtimes, multi-threaded workloads, and differential Callgrind flamegraph generation.
- **Ecosystem Recognition**: Listed in _The Rust Performance Book_, supported by `bencher` for continuous benchmarking dashboards, and distributed via `taiki-e/install-action` (`gungraun-runner@0.18.2`, Dec 2026) ([Gungraun GitHub](https://github.com/gungraun/gungraun); [taiki-e/install-action CHANGELOG](https://github.com/taiki-e/install-action/blob/main/CHANGELOG.md)).

## 2. 2025–2026 Evolution (`iai-callgrind` -> `gungraun 0.18`–`0.19`)

- **Crate Rename & API Modernization**: Migrating from `iai-callgrind` (`0.12.x`) to `gungraun` (`0.16`+) replaced generic `ValgrindTool` enums with concrete per-tool builders (`Callgrind::default().flamegraph(...)`, `Dhat::default()`) ([NomicFoundation/slang#1690](https://github.com/NomicFoundation/slang/issues/1690)).
- **`0.18` Parallelism & Container Runners**: Added `--parallel` / `GUNGRAUN_PARALLEL` + per-group `max_parallel` (`#565`), `const` generic parameters in benchmark functions (`#575`), `--valgrind-runner` / `GUNGRAUN_VALGRIND_RUNNER` (enabling containerized or Nix-sandboxed Valgrind execution, `#583`), `--env-clear` / `--envs`, and `gungraun::prelude` (`#585`) ([Gungraun Releases](https://github.com/gungraun/gungraun/releases)).
- **`0.19` First-Class Linux `perf` & Summary Schema `v7`**:
  - Promoted **Linux `perf`** to a first-class backend (`gungraun::ValgrindTool` -> `gungraun::Tool`, `client_request_defs` -> `stubs`, `client_requests` -> `act`).
  - Overhauled the JSON summary schema from **`v6` to `v7`** for easy `jq` and Rust (`gungraun-summary`) parsing: plain numeric values (removing `{"Int": ...}` wrappers), flat `metrics.Ir` keys, `{"new": ..., "old": ...}` diff objects, `output_dir`, and `Soft` / `Hard` `ToolRegression` thresholds ([Gungraun Releases](https://github.com/gungraun/gungraun/releases)).

## 3. Design Trade-Offs & Failure Modes

| Tool                                | Signal Type                                              | CI Stability                              | Best Used For                                           |
| :---------------------------------- | :------------------------------------------------------- | :---------------------------------------- | :------------------------------------------------------ |
| **Gungraun (`Callgrind` / `DHAT`)** | Deterministic instructions (`Ir`), cache sim, heap bytes | Very high (one-shot, immune to VM jitter) | PR CI regression gates on shared Linux runners          |
| **Gungraun (`Linux perf`)**         | Hardware CPU cycles & PMU counters                       | Medium-high (needs bare-metal/PMU access) | Real microarchitectural validation on dedicated runners |
| **Criterion / Divan**               | Statistical wall-clock time                              | Low on shared VMs; high on isolated hosts | Real-world latency & SIMD/branch-predictor effects      |

- **Failure Modes & Constraints**:
  1. **Estimated Cycles != Wall-Clock Time**: Gungraun explicitly warns that Callgrind's cycle estimate is a _relative comparison metric_, not a substitute for wall-clock timing—SIMD throughput, out-of-order execution, and lock contention can behave differently on real silicon (which is why `0.19` added Linux `perf`) ([Gungraun GitHub](https://github.com/gungraun/gungraun)).
  2. **Platform Support**: Requires Linux (or Valgrind-supported Unix); **cannot run on Windows** or macOS without a Linux container via `--valgrind-runner`.
  3. **Runner Version Lockstep**: `gungraun-runner` in `$PATH` must match the `gungraun` crate version (straightforward to pin hermetically in Nix `flake.nix` devShells).

## 4. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: Rename from `iai-callgrind` to `gungraun`, `0.18` features (`--parallel`, `const` generics, `--valgrind-runner`, `prelude`), `0.18.2` runner release (Dec 2026), `0.19` Linux `perf` integration and `v7` JSON summary schema (`Soft`/`Hard` `ToolRegression`, flat `metrics.Ir`), and Valgrind/Windows limitations.
- **Project Claims**: One-shot deterministic precision for CI regression detection is well-documented and corroborated by Rust Performance Book & Slang adoption; exact CI runtime overhead under Valgrind instrumentation (typically `10x`–`50x` slower than native per single iteration) must be budgeted by keeping benchmark input sizes small.
- **Speculation / Open Questions**: How reliably Linux `perf` PMU counters work inside our self-hosted Talos/Threadripper CI runners vs. Valgrind Callgrind on GitHub-hosted runners.

## 5. Relevance to `developing-today/code`, `id`, `Roc`, and Nix CI

- **Zero-Flake CI Perf Gates**: Pinning `gungraun-runner` + `valgrind` in our Nix flake enables deterministic `Soft`/`Hard` instruction-count (`Ir`) and heap-allocation (`DHAT`) regression gates on `id` CRDT/blob hot paths, `Roc Arcade` fixed-point physics, and `Fleet` parsers—even on noisy shared runners.
- **Next Step**: Prototype a Nix-pinned `gungraun 0.19` benchmark suite with `Soft`/`Hard` `Ir` + `DHAT` thresholds in [gungraun-ci-instruction-count-regression-gate-for-id-and-roc.md](./gungraun-ci-instruction-count-regression-gate-for-id-and-roc.md).
