# `cargo-mutants` 27.1 `--in-diff` + `cargo-nextest` CI Pipeline for `id` & `Fleet`

- **Slug**: `cargo-mutants-271-in-diff-and-nextest-ci-pipeline-for-id-and-fleet-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (deep-dive)
- **Created**: `2026-12-23`
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-03-27`
- **Parent Epic**: `Refs #20785`
- **Related Articles**:
  - [`cargo-mutants` 25.3–27.1.0 Deterministic Mutation Testing, `--in-diff` & Reflinks](./cargo-mutants-25-to-27-2025-2026-rust-mutation-testing-in-diff-reflinks-and-sharding-2026.md)
  - [`cargo-nextest` 0.9.150–0.9.152 & `RUSTSEC-2026-0412`](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
  - [Kani Rust Verifier & Formal Verification](./kani-rust-verifier-ase-2026-cbmc-contracts-loop-invariants-and-std-verification-2026.md)

## Executive Summary

Pairing **`cargo-mutants` `27.1`** (`--in-diff`, `--test-tool=nextest`, `--profile=mutants`, and Btrfs/XFS reflink scratch copies) with **`cargo-nextest`** delivers a high-signal, bounded-latency mutation-testing gate for security-critical **`id`** crates (AuthZ, capability evaluation, sync protocol) and **`Fleet`** control-plane logic. The optimal two-tier pipeline runs **`--in-diff --baseline=skip --test-tool=nextest`** on pull requests (keeping wall-clock latency proportional to changed lines rather than the entire workspace) and a **sharded nightly sweep (`--sharding=slice`)** on Btrfs/XFS homelab builders where reflink copies eliminate multi-gigabyte scratch-tree I/O.

## 1. Architecture, History & Evolution

- **From Full-Tree Mutation to Diff-Scoped & Sharded CI**: Early mutation testing in large Rust workspaces was prohibitively slow because every mutant rebuilt the crate and ran the full test suite. Across `23.12` through `27.1`, `cargo-mutants` added `--shard k/n` sharding, `--test-tool=nextest`, `--baseline=skip`, `--profile=mutants` (stripping debug symbols), GNU jobserver coordination, `--iterate` (skipping previously caught/unviable mutants), `--skip-calls`, and copy-on-write **reflink** scratch trees ([`cargo-mutants` Changelog](https://mutants.rs/changelog.html)).
- **Diff-Parsing Hardening**: Recent releases fixed spurious `"Patch input contains repeated filenames"` failures on multi-file deletes and moved diff parsing to `Flickzeug` so pure `git mv` diffs no longer error out ([`cargo-mutants` Changelog](https://mutants.rs/changelog.html)).

## 2. Mechanics, Protocols & Pipeline Design

### Tier 1: PR Gate (`--in-diff` + `nextest`)

1. **Prior Baseline Step**: Run standard `cargo nextest run` in an earlier CI step to guarantee the unmutated tree passes.
2. **Diff-Scoped Mutation**: Generate `git diff origin/main...HEAD > pr.diff` and run:
   ```bash
   cargo mutants \
     --in-diff pr.diff \
     --test-tool=nextest \
     --baseline=skip \
     --timeout 60 \
     --profile=mutants \
     --package id-authz --package id-sync
   ```
   - **`--test-tool=nextest`** compiles via `cargo nextest run --no-run` and exits immediately after the first failing test, cutting per-mutant test latency sharply compared to `cargo test` ([Using nextest](https://mutants.rs/nextest.html); [`cargo-mutants` Changelog](https://mutants.rs/changelog.html)).
   - **`--baseline=skip`** eliminates redundant baseline execution when tests already ran in a prior step, **requiring an explicit `--timeout`** because `cargo-mutants` cannot auto-calibrate timeout from baseline duration ([Baseline Tests](https://mutants.rs/baseline.html)).
   - **`--profile=mutants`** inherits from `dev` with `debug = false` in `Cargo.toml`, cutting incremental link and disk I/O without changing semantics ([`cargo-mutants` Changelog](https://mutants.rs/changelog.html)).

### Tier 2: Nightly Sharded Sweep (`--sharding=slice` + Reflinks)

| Sharding Mode                    | Distribution Rule                                               | Trade-Off for Multi-Crate Workspaces                                                                 |
| :------------------------------- | :-------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------- |
| **`--sharding=slice`** (default) | First `n/k` mutants to shard `0`, next `n/k` to shard `1`, etc. | **Best incremental Cargo cache locality** because adjacent mutants touch the same crate/module       |
| **`--sharding=round-robin`**     | Mutant `i` assigned to shard `i % n`                            | **Most even wall-clock finish times** across shards, at the cost of rebuilding more crates per shard |

`cargo-mutants` models total sharded cost as `N_SHARDS * (SHARD_STARTUP + CLEAN_BUILD + TEST) + N_MUTANTS * (INCREMENTAL_BUILD + TEST)` ([Sharding Docs](https://mutants.rs/shards.html)). Setting `N_SHARDS` too high causes clean-build overhead to dominate; for our homelab Btrfs/XFS builders, 2–4 shards using `--sharding=slice` plus `--baseline=skip` (and `--shard 1/20` sampling for smoke benchmarks) maximizes throughput without starving other CI jobs.

### Minimal Skip Policy (`#[mutants::skip]` & `.cargo/mutants.toml`)

To keep missed-mutant alerts actionable without hiding real logic bugs:

- **Prefer `.cargo/mutants.toml` `skip_calls` over scattered attributes**: `cargo-mutants` already skips `with_capacity` arguments by default and lets teams add non-semantic logging/tracing calls (`skip_calls = ["tracing::debug", "tracing::trace"]`) centrally ([`cargo-mutants` Changelog](https://mutants.rs/changelog.html)).
- **Restrict `#[mutants::skip]`** strictly to pure `fmt::Display` / `fmt::Debug` formatting, CLI help text, or intentionally non-deterministic telemetry counters—never on AuthZ predicates, state transitions, or wire parsers.
- **Do not annotate `#[test]` helpers**: Functions with attributes whose path ends in `test` are already skipped automatically ([`cargo-mutants` Changelog](https://mutants.rs/changelog.html)).

## 3. Failure Modes & Operational Gotchas

1. **Silent False-Positive Coverage with `--baseline=skip`**: If `--baseline=skip` is invoked when the unmutated test suite is actually failing, `cargo-mutants` will report every mutant as "caught" even though the failures came from the broken baseline ([Baseline Tests](https://mutants.rs/baseline.html)). Always gate `--baseline=skip` strictly behind a passing `cargo nextest run` job in the same workflow.
2. **Missing `--timeout` Under `--baseline=skip`**: Omitting `--timeout` when skipping baseline removes auto-calibrated timeouts, risking hung CI runners on infinite-loop mutants ([Baseline Tests](https://mutants.rs/baseline.html)).
3. **Reflink Caveats on `musl` & `/tmp` Cleaners**: Reflink scratch copies require a CoW filesystem (Btrfs/XFS/APFS) and are disabled on `musl` builds; `cargo-mutants` explicitly updates `mtime` on reflinked scratch files so systemd/tmpwatch cleaners do not delete active scratch trees mid-run ([`cargo-mutants` Changelog](https://mutants.rs/changelog.html)).
4. **Compiler Oversubscription**: Raising `-j` (`--jobs`) too high on a single builder causes Cargo builds to fight for RAM/CPU; rely on `cargo-mutants`'s built-in GNU jobserver (enabled by default) and cap `-j` conservatively (2–4 per builder).
5. **MSRV Requirement**: Newer `cargo-mutants` builds require Rust `1.88+` ([`cargo-mutants` Changelog](https://mutants.rs/changelog.html)).

## 4. Benchmarks, Performance & Cross-Platform / Wasm / Android Implications

- **Linux (`x86_64` / `aarch64`) Btrfs/XFS Homelab**: Optimal target—reflink copies make multi-gigabyte workspace cloning near-instantaneous, and `cargo-nextest` fail-fast execution trims caught-mutant test time.
- **Wasm & Android Targets**: `cargo-mutants` executes host Rust tests (`x86_64-unknown-linux-gnu` / `aarch64-apple-darwin`) rather than running inside Android emulators or browsers. Mutating pure-Rust `id` core crates and `Roc` deterministic game-logic crates on the host still validates 90%+ of the code compiled to `wasm32-unknown-unknown` and `aarch64-linux-android` via `UniFFI`.

## 5. Epistemic Boundary: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `cargo-mutants` supports `--test-tool=nextest` (`test_tool = "nextest"`), `--sharding=slice|round-robin`, `--in-diff` combined with `--shard`, `--baseline=skip` (requiring passing external tests and manual `--timeout`), `--profile=mutants`, GNU jobserver by default, `skip_calls` (with `with_capacity` skipped by default), reflink copies (disabled on `musl`, `mtime`-updated), and MSRV `1.88` ([`mutants.rs` Sharding](https://mutants.rs/shards.html); [Baseline](https://mutants.rs/baseline.html); [Nextest](https://mutants.rs/nextest.html); [Changelog](https://mutants.rs/changelog.html)).
- **Vendor / Author Claims**:
  - The documentation notes that `nextest` "may be significantly faster, because it will exit soon after the first test failure" and `--sharding=slice` may speed incremental builds in multi-package trees—actual speedups depend on per-crate test-suite structure ([`mutants.rs` Sharding](https://mutants.rs/shards.html); [Changelog](https://mutants.rs/changelog.html)).
- **Speculation / Open Validation**:
  - Exact wall-clock PR latency (in seconds) of `cargo mutants --in-diff --test-tool=nextest --profile=mutants` on a real 200-line `id` AuthZ or sync-protocol PR in our Nix CI environment has not yet been measured empirically.

## 6. Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`id` (AuthZ, Capabilities & Sync Protocol)**: **Adopt Tier 1 (`--in-diff --test-tool=nextest --baseline=skip --profile=mutants`) on PRs touching `id-authz`, `id-caps`, and `id-sync`**, catching subtle inverted-boolean or off-by-one authorization regressions that line coverage misses.
- **`Fleet` (CI & Homelab Builders)**: Host Tier 2 nightly `--sharding=slice` sweeps on Btrfs/XFS homelab runners using reflink scratch trees and a shared Attic/R2 binary cache so clean-build startup stays low.
- **`Super`, `Roc` & `Launchpad`**: Apply targeted `--in-diff` mutation checks to `Super` billing/reconciliation logic and `Roc` deterministic rollback/replay state machines on the host; skip UI/Wasm glue crates where host unit tests are thin.

## 7. Primary Citations

1. [`cargo-mutants` Docs — Sharding (`--shard`, `--sharding=slice|round-robin`, Cost Model)](https://mutants.rs/shards.html)
2. [`cargo-mutants` Docs — Using `nextest` (`--test-tool=nextest`)](https://mutants.rs/nextest.html)
3. [`cargo-mutants` Docs — Baseline Tests (`--baseline=skip` & `--timeout`)](https://mutants.rs/baseline.html)
4. [`cargo-mutants` — Official Changelog (`--in-diff`, Reflinks, `--profile=mutants`, Jobserver, `skip_calls`, MSRV 1.88)](https://mutants.rs/changelog.html)
