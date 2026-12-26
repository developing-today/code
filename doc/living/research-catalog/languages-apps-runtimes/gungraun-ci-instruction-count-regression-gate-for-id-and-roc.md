# `Gungraun 0.19` CI Instruction-Count & `DHAT` Regression Gate for `id` and `Roc`

- **Status**: `r2` (Deep Research Article — Promoted from `r1` Starter Draft)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [Gungraun 0.18 to 0.19 (2025–2026): Deterministic Valgrind Callgrind, Linux perf, and CI Regression Gates](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)
  - [Rust Global Allocator Benchmark: mimalloc v3 vs. jemalloc for id and Fleet](./rust-global-allocator-benchmark-mimalloc-v3-vs-jemalloc-for-id-and-fleet.md)
  - [Linux Rust Profiling: samply, perf, BOLT, and PGO](../software-tools/linux-rust-profiling-samply-perf-bolt-pgo.md)

## Executive Summary

**Gungraun** (formerly `iai-callgrind`, Apache-2.0/MIT) provides one-shot deterministic Rust benchmarking on stable toolchains by running target functions under **Valgrind `Callgrind`**, **`DHAT`**, and—as of the `0.19` series (`0.19.4`, July 10, 2026)—first-class **Linux `perf`** hardware counters. Because shared GitHub Actions runners suffer from 10%–35% wall-clock jitter due to noisy neighbors and CPU frequency scaling, wall-clock harnesses like `criterion` cannot enforce tight PR-level performance gates. Pairing Valgrind `Callgrind` (`Ir` instruction fetch counts) and `DHAT` (total heap bytes and allocation counts) on shared CI runners with Linux `perf` on dedicated self-hosted Threadripper runners gives `id`, `Roc`, `Launchpad`, `Super`, and `Fleet` a two-tier regression gate that catches algorithmic and allocation regressions deterministically on every pull request.

## History & Architectural Evolution (`iai-callgrind` → `0.18` → `0.19.4`)

1. **Origins (`iai` → `iai-callgrind` → `Gungraun`)**: The original `iai` crate pioneered single-run Callgrind benchmarking in Rust to eliminate wall-clock variance. `iai-callgrind` expanded the concept with `library_benchmark!` and `binary_benchmark!` macros, multi-tool Valgrind support (`DHAT`, `Massif`, `BBV`, `Memcheck`), and structured JSON summaries, before rebranding to **Gungraun** ([Gungraun repository](https://github.com/gungraun/gungraun)).
2. **The `0.18` Milestone**: The `0.18` series introduced three capabilities critical for monorepo CI:
   - Parallel benchmark execution via `--parallel` / `GUNGRAUN_PARALLEL` and `max_parallel` (`#565`), reducing suite wall-clock time on multi-core runners.
   - `const` generics support in `#[library_benchmark]` (`#575`) and `gungraun::prelude` (`#585`) for ergonomic parameterized suites across fixed-size buffers or hash widths.
   - `--valgrind-runner` / `GUNGRAUN_VALGRIND_RUNNER` (`#583`), allowing Valgrind execution to be delegated into a containerized or Nix-sandboxed Linux environment, alongside `--env-clear` / `--envs` for hermetic environment hygiene. Prebuilt `gungraun-runner` binaries are distributed via `taiki-e/install-action` (e.g., `gungraun-runner@0.18.2` in [taiki-e/install-action CHANGELOG](https://github.com/taiki-e/install-action/blob/main/CHANGELOG.md)).
3. **The `0.19` Series (`0.19.4`, July 10, 2026)**: `0.19` promoted **Linux `perf`** to a first-class backend under `gungraun::Tool` and overhauled the JSON summary schema from `v6` to `v7`, flattening metric payloads into plain numeric values (`metrics.Ir`), standardized `{"new": ..., "old": ...}` diff objects, `output_dir` metadata, and explicit `Soft` / `Hard` `ToolRegression` thresholds ([Gungraun Releases](https://github.com/gungraun/gungraun/releases)). `0.19.4` specifically fixed default regression limit handling (`#684`) so unconfigured thresholds behave predictably in CI.

## Mechanics, Schema `v7`, & Two-Tier Gate Architecture

### Execution Model & Determinism

- **Library vs. Binary Benchmarks**: `library_benchmark!` compiles a thin harness binary that invokes the target Rust function under Valgrind with `--toggle-collect` scoped tightly around the benchmarked symbol, isolating setup/teardown allocations from measured `Ir` and `DHAT` counts. `binary_benchmark!` measures full CLI invocations (ideal for `id` CLI commands or `roc` compiler subcommands) including process startup and I/O parsing.
- **Valgrind `Callgrind` + `DHAT` Tier (Shared Runners)**: `Callgrind` simulates an instruction cache and counts exact retired x86_64/aarch64 instructions (`Ir`), L1/LL cache misses (`Dr`, `Dw`, `I1mr`, `DLmr`), and estimated cycles. Because `Ir` depends only on the compiled binary and deterministic inputs, run-to-run variance on identical binaries is effectively 0%. `DHAT` records `TotalBytes`, `TotalBlocks`, `AtTGmaxBytes`, and `AtTEndBytes`, catching accidental `.clone()` or `Vec` reallocation regressions that barely move `Ir`.
- **Linux `perf` Tier (Dedicated Hardware)**: `0.19`'s native `perf` backend reads hardware PMU counters (`cycles`, `instructions`, `branch-misses`, `cache-misses`) at native execution speed without Valgrind's dynamic binary instrumentation overhead. This requires `perf_event_paranoid <= 1` (or `CAP_PERFMON`) and dedicated cores (e.g., homelab Threadripper runners), making it complementary to—rather than a replacement for—shared-runner `Callgrind`.

### Recommended `Soft` vs. `Hard` Thresholds & `v7` JSON Integration

| Benchmark Tier    | Tool Backend | Metric                       | `Soft` Limit (Warn) | `Hard` Limit (Fail PR) | Primary Catch                                   |
| :---------------- | :----------- | :--------------------------- | :------------------ | :--------------------- | :---------------------------------------------- |
| Shared CI PR Gate | `Callgrind`  | `Ir` (Instructions)          | `+2.0%`             | `+5.0%`                | Algorithmic / loop / serialization regressions  |
| Shared CI PR Gate | `DHAT`       | `TotalBytes` / `TotalBlocks` | `+1.0%`             | `+5.0%`                | Hidden heap allocations, `String`/`Vec` churn   |
| Dedicated HW Gate | Linux `perf` | `cycles` / `branch-misses`   | `+3.0%`             | `+8.0%`                | SIMD, cache-line false sharing, lock contention |

- **Why `Soft` vs. `Hard` Matters Across `rustc` Upgrades**: Minor LLVM codegen shifts during a `rustc` or Nix flake bump commonly move `Ir` by `0.5%–1.8%`. Setting `Soft` at `+2.0%` (annotation/comment only) and `Hard` at `+5.0%` prevents false-positive build breaks while still blocking accidental $O(N^2)$ loops or extra serialization passes. When bumping `rustc`, regenerate baselines in the toolchain-bump PR itself.
- **`v7` JSON & CI Reporting**: `gungraun 0.19`'s `v7` JSON (`output_dir` + flat `metrics.Ir` + `{"new": ..., "old": ...}`) can be parsed directly with a 15-line `jq` script to post a concise Markdown diff table on GitHub PRs or ingested into `bencher` for longitudinal trend tracking across `main`.

## Trade-offs, Failure Modes & Limitations

- **Simulated Cycles $\neq$ Real Silicon Wall-Clock**: Callgrind's cache model ignores out-of-order execution width, hardware prefetchers, AVX-512/NEON vector port pressure, and multi-threaded lock contention. A branchless SIMD optimization can _increase_ `Ir` slightly while cutting real wall-clock latency by 3x. Always exempt SIMD/allocator micro-kernels from strict `Ir`-only hard gates and verify them on the Linux `perf` tier (see [Linux Rust Profiling: samply, perf, BOLT, and PGO](../software-tools/linux-rust-profiling-samply-perf-bolt-pgo.md)).
- **10x–50x Valgrind Slowdown**: Dynamic binary instrumentation slows execution roughly 10x–50x (and up to ~100x under `DHAT`). Benchmark inputs must stay small (microseconds to low milliseconds native) to keep CI budgets under 2–3 minutes; use `--parallel` to amortize multi-benchmark suites.
- **Strict Crate / Runner Version Lockstep**: `gungraun` requires `gungraun-runner` to match the crate version exactly. Drift between `Cargo.lock` and CI runner images causes immediate harness failures. Pin both in the repository's Nix `flake.nix` (`devShell` + CI derivation) rather than relying on unpinned global installs.
- **Cross-Platform, Wasm & Android Constraints**: Valgrind and Linux `perf` are natively Linux-only. macOS (Apple Silicon) and Windows developers cannot run `Callgrind` natively; they must invoke Linux containers via `--valgrind-runner` (or Nix remote builders). Neither `Callgrind` nor `perf` instruments `wasm32-unknown-unknown` directly—for Wasm targets (`Roc` browser shell / `ROC Arcade`), gate native host-compiled core logic with Gungraun and pair it with Wasm binary-size and headless-browser frame-time checks. Android ARM64 targets require native Linux `aarch64` runners or on-device `simpleperf`.

## Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id` (iroh / CRDT / BLAKE3 Hot Paths)**: Gate document diffing, Loro/CRDT merge passes, BLAKE3 chunk hashing, and postcard/CBOR framing with `Callgrind` (`Ir`) + `DHAT` (`TotalBlocks`) so zero-copy invariants never regress silently. Pair with [mimalloc v3 vs. jemalloc](./rust-global-allocator-benchmark-mimalloc-v3-vs-jemalloc-for-id-and-fleet.md) to verify allocator overhead under `DHAT`.
- **`Roc` & `ROC Arcade`**: Use `binary_benchmark!` to track `roc check` / `roc build` instruction counts on canonical arcade modules and `library_benchmark!` on deterministic fixed-timestep simulation ticks (`60 Hz` step functions) to prevent frame-budget creep.
- **`Launchpad` & `Super`**: Guard Nix flake evaluation wrappers, task-graph topological sorts, and CLI startup latency with `binary_benchmark!` so interactive developer tooling stays sub-20ms.
- **`Fleet`**: Run the `0.19` Linux `perf` backend on dedicated Threadripper nodes for network packet scheduling, container-state reconciliation, and storage I/O queues where real cache hierarchy and lock contention dominate.

## Epistemic Separation

### Verified Facts

- Gungraun is the renamed successor to `iai-callgrind` (Apache-2.0/MIT) supporting `library_benchmark!` and `binary_benchmark!` on stable Rust ([Gungraun repository](https://github.com/gungraun/gungraun)).
- Gungraun `0.18` added `--parallel` / `GUNGRAUN_PARALLEL` + `max_parallel` (`#565`), `const` generics (`#575`), `--valgrind-runner` (`#583`), and `gungraun::prelude` (`#585`); `taiki-e/install-action` distributes `gungraun-runner@0.18.2` ([taiki-e/install-action CHANGELOG](https://github.com/taiki-e/install-action/blob/main/CHANGELOG.md)).
- Gungraun `0.19` (`0.19.4`, July 10, 2026) promoted Linux `perf` to a first-class `gungraun::Tool` backend, migrated JSON summaries from `v6` to `v7` (flat `metrics.Ir`, `{"new": ..., "old": ...}` diffs, `Soft`/`Hard` `ToolRegression`), and fixed default regression limits (`#684`) ([Gungraun Releases](https://github.com/gungraun/gungraun/releases)).

### Vendor / Project Claims

- Gungraun documentation characterizes Valgrind `Callgrind` runs as deterministic single-shot measurements suitable for noisy CI runners where wall-clock benchmarks fluctuate.

### Speculation & Open Questions

- Exact `Soft`/`Hard` threshold tuning (`+2%`/`+5%` proposed above) should be calibrated empirically across 30+ real `id` and `Roc` PRs—including at least one `rustc` minor upgrade—before enforcing blocking merge checks.
- Wrapping `--valgrind-runner` around a Nix `bubblewrap` sandbox on macOS via OrbStack/Lima requires a dedicated smoke test to confirm zero path-remapping issues in `v7` JSON `output_dir` emission.

## Primary Citations

- [Gungraun — GitHub Repository](https://github.com/gungraun/gungraun)
- [Gungraun — Releases (`0.18` through `0.19.4`)](https://github.com/gungraun/gungraun/releases)
- [taiki-e/install-action — CHANGELOG (`gungraun-runner`)](https://github.com/taiki-e/install-action/blob/main/CHANGELOG.md)
