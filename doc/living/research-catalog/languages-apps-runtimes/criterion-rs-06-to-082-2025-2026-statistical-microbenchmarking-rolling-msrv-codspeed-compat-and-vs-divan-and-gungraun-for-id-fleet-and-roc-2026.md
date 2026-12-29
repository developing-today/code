# `criterion.rs` (`0.6`–`0.8.2`, 2025–2026): Statistical Rust Microbenchmarking, Rolling MSRV, `codspeed-criterion-compat`, and vs. `divan` & `gungraun` for `id`, `Fleet`, and `Roc`

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`research-library-lane3`)
- **Series**: `research-library-lane3-b158-v1`
- **Status**: Living Reference (`2026-12-29`)
- **Related Issues**: `Refs #20785`

## 1. Executive Summary

**`criterion.rs`** (dual-licensed Apache-2.0 / MIT) has been Rust's foundational stable-compatible, statistics-driven microbenchmarking harness for nearly a decade. Originally created by Jorge Aparicio (`@japaric`) and long steered by Brook Heisler (`@bheisler`), maintenance transitioned under the `criterion-rs` organization to **David Himmelstrup (`@lemmih`)** and **Berkus Karchebnyi (`@berkus`)** ([crates.io — `criterion 0.8.1`](https://crates.io/crates/criterion/0.8.1)). Through **2025–2026**, `criterion` progressed from `0.6.0` → `0.7.0` (July 25, 2025) → `0.8.0` / `0.8.1` (December 7, 2025) → **`0.8.2` (February 4, 2026)** ([`criterion.rs` CHANGELOG](https://github.com/criterion-rs/criterion.rs/blob/master/CHANGELOG.md); [Docs.rs — `criterion 0.8.2`](https://docs.rs/crate/criterion/latest/source/README.md)).

In 2026, `criterion.rs` no longer stands alone: **`divan`** offers a lighter, ergonomic wall-clock API (and is now CodSpeed's recommended choice for new projects), while **`gungraun`** (formerly `iai-callgrind`) provides deterministic Valgrind/Callgrind and Linux `perf` instruction-count gating for noisy CI runners. For `developing-today/code` (`id`, `Fleet`, `Super`, `Launchpad`, and `Roc` host libraries), `criterion.rs` remains valuable where **rich local statistical baselines, OLS regression plots, custom `Measurement` plugins, or drop-in `codspeed-criterion-compat` migration** matter—while deterministic CI regression gates should stay on `gungraun` or CodSpeed instrumentation.

## 2. Architecture, Statistical Engine & 2025–2026 Evolution

### How `criterion.rs` Measures Code

- **Stable Harness (`harness = false`)**: Runs as a standalone Cargo `[[bench]]` binary without nightly Rust's unstable `#[bench]`/`libtest` feature.
- **Linear vs. Flat Sampling Modes**: By default, linear sampling executes increasing iteration counts across samples and fits an **Ordinary Least Squares (OLS) regression slope** (`time / iteration`) to amortize harness overhead; slow benchmarks switch to flat sampling (equal iteration counts per sample) ([Criterion.rs Book — Plots & Graphs](https://bheisler.github.io/criterion.rs/book/user_guide/plots_and_graphs.html)).
- **Bootstrapped Statistics & Outlier Detection**: Resamples measurements via bootstrapping to report confidence intervals for Mean, Median, MAD, SD, and Slope, flags mild/severe outliers, and tests statistically significant performance changes against saved baselines (`--save-baseline` / `--baseline`) stored under `target/criterion/`.
- **Plotting & Reporting**: Generates HTML reports and PDF/regression charts using `gnuplot` by default, falling back to the pure-Rust **`plotters`** crate when `gnuplot` is absent (`features = ["html_reports"]`).
- **Pluggable `Measurement` Trait**: Supports non-wall-clock plugins such as `criterion-cycles-per-byte` (CPU cycle counters) alongside async runtime runners.

### 2025–2026 Release & Policy Highlights

- **`0.6.0` → `0.7.0` (Jul 25, 2025) → `0.8.0` / `0.8.1` (Dec 7, 2025) → `0.8.2` (Feb 4, 2026)**: Ecosystem dependency alignment (`criterion-plot`, modern Rust edition/clippy updates) and steady maintenance across the Rust ecosystem ([`criterion.rs` CHANGELOG](https://github.com/criterion-rs/criterion.rs/blob/master/CHANGELOG.md)).
- **Rolling 3-Minor MSRV Policy**: `criterion.rs` explicitly supports only the **last three stable minor releases of Rust** (as of `0.8.2`, Rust `1.88+`, oldest believed working `1.86`), and bumping MSRV is documented as a non-breaking change ([Docs.rs — `criterion 0.8.2`](https://docs.rs/crate/criterion/latest/source/README.md)). Workspaces pinning older MSRVs must pin a specific `criterion` patch version.
- **CodSpeed Drop-In Bridge (`codspeed-criterion-compat` & `codspeed-criterion-compat-walltime v5.0.2`)**: Teams with existing `criterion` suites can keep their exact benchmark code and add `cargo add --dev codspeed-criterion-compat --rename criterion` to run unmodified locally while switching to deterministic CPU simulation or macro-runner walltime measurement in CI ([CodSpeed — `criterion.rs` Compat](https://codspeed.io/docs/reference/codspeed-rust/criterion); [`codspeed-criterion-compat-walltime v5.0.2`, Sep 17, 2026](https://crates.io/crates/codspeed-criterion-compat-walltime)).

## 3. Comparative Matrix: `criterion.rs` vs. `divan`, `gungraun`, and CodSpeed

| Dimension                  | `criterion.rs` (`0.8.2`)                                                          | `divan`                                        | `gungraun` (`0.19`–`0.20`)                                                 | CodSpeed (`compat-walltime v5.0.2`)                                |
| -------------------------- | --------------------------------------------------------------------------------- | ---------------------------------------------- | -------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| **Primary Metric**         | Wall-clock time (OLS regression + bootstrapped CI) or custom `Measurement`        | Wall-clock time + optional allocation counting | Valgrind Callgrind/Cachegrind/DHAT instruction/cache counts + Linux `perf` | CPU simulation (hardware-agnostic) or hosted macro-runner walltime |
| **CI Noise Resistance**    | **Low** on shared cloud VMs (turbo boost, noisy neighbors, thermal drift)         | **Low** on shared cloud VMs                    | **Very High** (deterministic one-shot instruction counts)                  | **High** (CPU simulation or dedicated macro runners)               |
| **Compile-Time & Deps**    | Heavy (`plotters`, `tinytemplate`, `serde`, `clap`, `regex` under `html_reports`) | Light & fast macro-driven API                  | Moderate (requires `gungraun-runner` + Valgrind / Linux `perf`)            | Lightweight compat shim; requires `cargo-codspeed` in CI           |
| **HTML Plots & Baselines** | Built-in (`gnuplot` / `plotters`, `target/criterion/` baselines)                  | Clean terminal tables (no built-in HTML plots) | Callgrind/DHAT flamegraphs & baseline diffs                                | Hosted dashboard + automatic PR flamegraphs                        |
| **Platform Support**       | Linux, macOS, Windows (native hosts)                                              | Linux, macOS, Windows (native hosts)           | **Linux / Valgrind-supported targets only** (no Windows)                   | Official CLI on Ubuntu `22.04`/`24.04`/`26.04` & Debian `12`       |

## 4. Failure Modes & Cross-Platform / Wasm / Android Implications

- **Shared-Runner False Positives/Negatives**: Running `criterion.rs` as a blocking PR gate on standard GitHub Actions runners produces noisy `5%`–`20%` swings from VM scheduling and CPU frequency scaling. Even CodSpeed warns against walltime mode on standard hosted VMs ([`CodSpeedHQ/codspeed`](https://github.com/CodSpeedHQ/codspeed)).
- **Compile-Time Tax from `html_reports`**: Enabling `html_reports` in workspace dev-dependencies pulls in `plotters` and image/font dependencies on every clean build. Disable `default-features` (`default-features = false`) when HTML charts aren't needed in CI.
- **Microbenchmark Blind Spots**: Tight `black_box` loops keep data hot in L1 cache and branch predictors warmed, hiding real-world LLC misses, allocator contention, and lock/I/O latency that surface under `samply`, `tracy`, or `perfetto`.
- **Wasm & Android Limitations**: `criterion.rs` assumes a native CLI process with local filesystem baseline persistence (`target/criterion/`) and optional `gnuplot` subprocesses; it does not run natively inside `wasm32-unknown-unknown` browsers or Android APKs. Measure Wasm kernels via host-side Wasmtime harnesses or browser `performance.now()`, and measure Android hot paths via Jetpack Benchmark / `artmetric` or `simpleperf` / `perfetto`.

## 5. Concrete Relevance to `developing-today/code` (`id`, `Fleet`, `Super`, `Launchpad`, `Roc`)

1. **Use a Two-Tier Benchmarking Split (`gungraun` for CI Gates, `divan`/`criterion` for Local Wall-Clock Tuning)**:
   - Keep **PR regression gates** on **`gungraun`** (already documented in Lane 3) so noisy GitHub/Nix CI runners never flake on `id` CRDT, `Fleet` codec, or `Roc` runtime benchmarks.
   - Use **`divan`** for brand-new local wall-clock + allocation microbenchmarks (smaller dependency graph, faster compiles, CodSpeed-recommended), and reserve **`criterion.rs` (`0.8.2`, `default-features = false` in CI)** for deep local statistical investigations (OLS regression plots, `--save-baseline` A/B comparisons before/after PGO/BOLT or SIMD/OpenBLAS changes, or crates that already use `criterion`).
2. **Pin `criterion` Carefully Against Workspace MSRV**: Because `criterion.rs` follows a rolling 3-minor MSRV policy (`1.88+` as of `0.8.2`), track it in workspace `[workspace.dependencies]` alongside Nix toolchain pins rather than letting individual crates drift.
3. **Always Pair Microbenchmarks with Full-Stack Profiling**: After a `criterion` or `divan` microbenchmark shows an improvement in `id` or `Fleet`, confirm end-to-end impact under `samply` or `perfetto` so L1-hot micro-wins don't regress real-world tail latency.

## 6. Verified Facts vs. Engineering Recommendations

- **Verified Facts**: `criterion.rs` maintainer transition (`@japaric` → `@bheisler` → `@lemmih` & `@berkus`), dual Apache-2.0/MIT license, `0.6.0` / `0.7.0` (Jul 25, 2025) / `0.8.1` (Dec 7, 2025) / `0.8.2` (Feb 4, 2026) releases, rolling 3-minor MSRV policy (`1.88+`), linear/flat sampling + `gnuplot`/`plotters` fallback, `codspeed-criterion-compat` and `codspeed-criterion-compat-walltime v5.0.2` (Sep 17, 2026), and CodSpeed's walltime VM warning and `divan` recommendation are verified directly from the primary sources below.
- **Engineering Recommendations**: Section 5's two-tier `gungraun` (CI) + `divan`/`criterion` (local) split and `default-features = false` workspace guidance are architectural recommendations for `developing-today/code`.

## 7. Primary Sources & Cross-References

### Primary External Sources

- [`criterion-rs/criterion.rs` — `CHANGELOG.md` (through `0.8.2`, Feb 4, 2026)](https://github.com/criterion-rs/criterion.rs/blob/master/CHANGELOG.md)
- [Docs.rs — `criterion 0.8.2` README & Rolling MSRV Policy](https://docs.rs/crate/criterion/latest/source/README.md)
- [crates.io — `criterion 0.8.1` Maintainers & Metadata (Dec 7, 2025)](https://crates.io/crates/criterion/0.8.1)
- [Criterion.rs User Guide — Plots & Graphs (OLS Linear vs. Flat Sampling, `gnuplot` / `plotters`)](https://bheisler.github.io/criterion.rs/book/user_guide/plots_and_graphs.html)
- [CodSpeed Docs — `criterion.rs` Compatibility Layer](https://codspeed.io/docs/reference/codspeed-rust/criterion)
- [crates.io — `codspeed-criterion-compat-walltime v5.0.2` (Sep 17, 2026)](https://crates.io/crates/codspeed-criterion-compat-walltime)
- [`CodSpeedHQ/codspeed` — Walltime VM Caveats & Instruments](https://github.com/CodSpeedHQ/codspeed)

### Related Lane 3 Catalog Documents

- [`divan` & CodSpeed (2025–2026): Rust Benchmarking, CPU Instrumentation, Walltime & CI Noise](./divan-and-codspeed-2025-2026-rust-benchmarking-cpu-instrumentation-walltime-and-ci-noise-2026.md)
- [`divan` & CodSpeed vs. `gungraun` for `id`, `Fleet` & PGO CI Gates (2026)](./divan-and-codspeed-vs-gungraun-for-id-fleet-and-pgo-ci-gates-2026.md)
- [`gungraun` `0.18`–`0.19` (2025–2026): Deterministic Valgrind Callgrind, Linux `perf` & CI Regression Gates](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)
- [`cargo-pgo` & BOLT Release Pipeline with `gungraun` Gates for `id` & `Fleet` (2026)](./cargo-pgo-and-bolt-release-pipeline-with-gungraun-gates-for-id-and-fleet-2026.md)
- [`samply` & Bytehound: Rust CPU/Memory Profiling vs. `perf` (2026)](./samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md)
- [Tracy `0.13.1` & `tracy-client`: Feature Flags, Security Boundaries vs. Perfetto & `samply` (2026)](./tracy-0131-and-rust-tracy-client-tracing-tracy-feature-flags-security-boundaries-vs-perfetto-and-samply-2026.md)
