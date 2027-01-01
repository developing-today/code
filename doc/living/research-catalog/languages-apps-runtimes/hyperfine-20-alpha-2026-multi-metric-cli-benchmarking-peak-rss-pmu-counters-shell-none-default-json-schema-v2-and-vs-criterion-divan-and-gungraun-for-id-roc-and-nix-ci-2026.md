# hyperfine 2.0 (2026): Multi-Metric CLI Benchmarking (Peak RSS, Instructions, Cycles, Cache/Branch Misses), `--shell=none` Default, JSON Schema v2, and Role vs. Criterion, Divan, and Gungraun

- **Status**: Living research catalog entry (`r2`)
- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Program / Tracking Refs**: `Refs #20785`
- **Snapshot Date**: 2027-01-01
- **Repository & License**: [`sharkdp/hyperfine`](https://github.com/sharkdp/hyperfine) (`MIT OR Apache-2.0`, Rust)

## 1. Executive Summary

While in-process Rust benchmarking frameworks—[Criterion `0.8`](./criterion-rs-06-to-082-2025-2026-statistical-microbenchmarking-rolling-msrv-codspeed-compat-and-vs-divan-and-gungraun-for-id-fleet-and-roc-2026.md), [Divan](./divan-and-codspeed-2025-2026-rust-benchmarking-cpu-instrumentation-walltime-and-ci-noise-2026.md), and [Gungraun `0.19` (formerly Iai-Callgrind)](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)—measure hot Rust functions inside a single process, they miss whole-process costs: dynamic linker startup, allocator RSS footprints, cross-language CLI comparisons (Rust vs. Zig vs. Roc vs. C), and Nix-wrapped binary overhead. In October 2026, **`hyperfine` `v2.0.0-alpha.1`** transformed the standard CLI benchmarking tool into a **multi-metric, hardware-counter-aware, shell-free process benchmarker**:

1. **Multi-Metric Support (`--metrics`)**: Moves beyond wall-clock time to natively collect **peak resident memory (`memory_peak_resident`)**, **instructions**, **CPU cycles**, **cache misses**, and **branch misses**—defaulting to `time_wall_clock,memory_peak_resident` on Unix (wall-clock only on Windows) with inline unit formatting (`--metrics time_wall_clock:ms,memory_peak_resident:MiB`) ([`sharkdp/hyperfine` Releases](https://github.com/sharkdp/hyperfine/releases)).
2. **Direct Execution Default (`--shell=none`) + `--env`**: Commands now spawn directly without an intermediate `sh`/`cmd.exe` wrapper, removing shell-startup noise and calibration jitter. Explicit shell syntax uses `-S` (`--shell=default`), while shell-free environment overrides use `--env 'OMP_NUM_THREADS={threads}'` ([`sharkdp/hyperfine` README](https://github.com/sharkdp/hyperfine)).
3. **JSON Export Schema v2 (`--export-json`) & Breaking Flag Cleanup**: Introduces a structured `schema_version: 2` JSON format with run `metadata` (version, UTC timestamp, OS/arch), per-run `measurements`, and per-metric `summary` statistics (always normalized to seconds and bytes), while removing `--time-unit`/`-u`, `--sort`, and `--reference`/`--reference-name` (first command is always the baseline reference).

---

## 2. `hyperfine 2.0` Architecture & Breaking Changes

### 2.1 Execution Model & Noise Reduction

- **Adaptive Run Sizing**: Automatically runs at least `10` iterations and targets ~`3` seconds of total measurement per command (configurable via `--warmup`, `--min-runs`, `--prepare`, `--conclude`, `--cleanup`), applying statistical outlier detection to flag background interference or cold-cache anomalies ([`sharkdp/hyperfine` README](https://github.com/sharkdp/hyperfine)).
- **Parameterized Sweeps**: Supports integer/decimal scans (`-P` / `--parameter-scan` with `-D` step size), discrete lists (`-L` / `--parameter-list`), and `$HYPERFINE_ITERATION` (zero-based per-run index) for isolated output artifacts without cross-run filesystem collisions.
- **Direct Exec vs. Shell Overhead**: In `1.x`, every command defaulted to spawning `/bin/sh -c` and subtracting an estimated empty-shell startup time—introducing variance on fast (<10 ms) Rust/Zig binaries. Making `--shell=none` the `2.0` default eliminates that noise floor, while `--env` lets parameterized sweeps inject variables like `OMP_NUM_THREADS={threads}` without re-introducing a shell.

### 2.2 JSON Schema v2 & Export Matrix

- **`schema_version: 2` Breaking Migration**: Existing CI parsers reading `results[i].mean` or `results[i].times` break under `2.0` and must migrate to `results[i].summary.time_wall_clock.mean` and `results[i].measurements[j].time_wall_clock.value` (with identical summary blocks for `memory_peak_resident`, instructions, cycles, etc.) ([`sharkdp/hyperfine` Releases](https://github.com/sharkdp/hyperfine/releases)).
- **Format Coverage Difference**: `--export-json` and `--export-csv` emit **all** selected `--metrics`, whereas `--export-markdown`, `--export-asciidoc`, and `--export-orgmode` emit **only the primary metric** (the first entry in `--metrics`). Bundled Python plotting scripts now run via `uv` and accept `--metric`.

---

## 3. Benchmarking Stack Comparison (Late 2026)

| Tool                                     | Scope                             | Metrics Collected                                                       | CI Determinism                                          | Cross-Language (Rust/Zig/Roc/C)    | Best Role in `developing-today/code`                                                                                                                                                          |
| ---------------------------------------- | --------------------------------- | ----------------------------------------------------------------------- | ------------------------------------------------------- | ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`hyperfine` `2.0`**                    | End-to-end CLI / whole process    | Wall-clock, **peak RSS**, **instructions, cycles, cache/branch misses** | High on `instructions` (Linux PMU); noisy on wall-clock | **Yes** (any executable)           | CLI startup, [allocator RSS](./rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md), PGO/BOLT binary A/B, Roc/Zig/Rust tool comparisons |
| **`Gungraun` `0.19`** (ex-Iai-Callgrind) | Rust library functions & binaries | Valgrind Callgrind/Cachegrind instruction & cache simulation, DHAT      | **Deterministic** (~0% jitter on shared CI runners)     | Rust harness (can invoke binaries) | PR regression gates in GitHub Actions / Nix CI                                                                                                                                                |
| **`Criterion` `0.8`**                    | Rust microbenchmarks              | Wall-clock with bootstrap CIs, outlier analysis, saved baselines        | Noisy on shared CI; strong on bare metal                | Rust only                          | Deep statistical microbenchmarks on dedicated Threadripper/bare-metal runner                                                                                                                  |
| **`Divan`**                              | Rust microbenchmarks              | Wall-clock + **allocation counts/bytes** + throughput                   | Noisy on shared CI; fast local dev loop                 | Rust only                          | Fast local iteration & allocation regression checks                                                                                                                                           |

---

## 4. Failure Modes & Concrete Relevance to `id`, Roc, Fleet & Nix CI

1. **Whole-Binary PGO / BOLT & Allocator Verification**: Pair [Gungraun CI gates](./cargo-pgo-and-bolt-release-pipeline-with-gungraun-gates-for-id-and-fleet-2026.md) with `hyperfine 2.0 --metrics time_wall_clock:ms,memory_peak_resident:MiB,instructions` to verify that PGO/BOLT or `mimalloc`/`jemalloc` changes actually improve end-to-end CLI latency and peak RSS—not just isolated inner loops.
2. **PMU Permission Caveat in Containers / CI**: Hardware counter metrics (`instructions`, `cycles`, cache/branch misses) require Linux `perf_event_open` access (`kernel.perf_event_paranoid <= 1` or `CAP_PERFMON`); on restricted GitHub-hosted runners, `hyperfine 2.0` wall-clock + `memory_peak_resident` still work cleanly while PMU instruction gates should run on self-hosted Linux/homelab runners or fall back to `Gungraun` Valgrind.
3. **Update Any `1.x` Benchmark Scripts Before Pinning `2.0`**: Any CI script consuming `--export-json`, `-u`/`--time-unit`, `--sort`, or `--reference` must be updated for `schema_version: 2`, `--metrics`, and positional reference ordering; keep `hyperfine` pinned explicitly in Nix flakes (`nixpkgs`) so `1.x` → `2.0` does not silently break downstream JSON parsers or Bencher adapters ([Bencher Adapters](https://bencher.dev/de/docs/explanation/adapters/)).

---

## 5. Related Entries in This Catalog

- [Criterion.rs `0.6`–`0.8.2` (2025–2026): Statistical Microbenchmarking vs. Divan & Gungraun](./criterion-rs-06-to-082-2025-2026-statistical-microbenchmarking-rolling-msrv-codspeed-compat-and-vs-divan-and-gungraun-for-id-fleet-and-roc-2026.md)
- [Divan & CodSpeed (2025–2026): CPU Instrumentation, Wall-Time & CI Noise](./divan-and-codspeed-2025-2026-rust-benchmarking-cpu-instrumentation-walltime-and-ci-noise-2026.md)
- [Gungraun `0.18`–`0.19` (2025–2026): Deterministic Valgrind/Callgrind & CI Regression Gates](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)
- [Cargo PGO & BOLT Release Pipeline with Gungraun Gates for `id` & Fleet (2026)](./cargo-pgo-and-bolt-release-pipeline-with-gungraun-gates-for-id-and-fleet-2026.md)
- [Rust Binary Size & Monomorphization Profiling (`cargo-bloat`, `cargo-llvm-lines`, `twiggy`, `bloaty`, 2026)](./cargo-bloat-012-cargo-llvm-lines-twiggy-bloaty-and-min-sized-rust-2025-2026-binary-size-and-monomorphization-profiling-for-id-roc-and-launchpad-2026.md)
- [Rust Allocators (2026): `jemalloc`, `mimalloc v3`, `dhat` & RSS Trade-offs](./rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md)
- [Samply & Bytehound Rust CPU/Memory Profiling vs. `perf` (2026)](./samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md)

## 6. Primary Sources

- David Peter (`sharkdp`) — [`sharkdp/hyperfine` GitHub Repository & `2.0` Documentation](https://github.com/sharkdp/hyperfine) and [`sharkdp/hyperfine` Releases (`v2.0.0-alpha.1`, Oct 2026: `--metrics`, `--shell=none`, `--env`, JSON Schema v2)](https://github.com/sharkdp/hyperfine/releases).
- Ecosystem Comparisons — [FAUN.dev: Criterion.rs vs. Divan (2026)](https://faun.dev/toolbox/criterionrs-vs-divan/), [Gungraun on Lib.rs (Sep 2026)](https://lib.rs/crates/gungraun), and [Bencher Benchmark Harness Adapters (`rust_gungraun`, `shell_hyperfine`)](https://bencher.dev/de/docs/explanation/adapters/).
