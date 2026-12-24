# `cargo-mutants` 25.3–27.1.0 (2025–2026): Deterministic Rust Mutation Testing, `--in-diff`, Reflinks & Sliced Sharding

- **Slug**: `cargo-mutants-25-to-27-2025-2026-rust-mutation-testing-in-diff-reflinks-and-sharding-2026`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2`
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related Catalog Items**:
  - [`cargo-mutants` 27.1 `--in-diff` + `cargo-nextest` CI Pipeline for `id` & `Fleet` (Starter)](./cargo-mutants-271-in-diff-and-nextest-ci-pipeline-for-id-and-fleet-starter.md)
  - [`cargo-nextest` 0.9.150–0.9.152 & `RUSTSEC-2026-0412`](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
  - [Kani Rust Verifier & Formal Verification](./kani-rust-verifier-ase-2026-cbmc-contracts-loop-invariants-and-std-verification-2026.md)

## 1. Architecture & 2025–2026 CalVer Evolution (`25.3` -> `27.1.0`)

**`cargo-mutants`** (MIT license, MSRV `1.88`, CalVer releases `26.0.0` in Dec 2025, `26.2.0` in Jan 2026, and **`27.1.0`** in Jun 2026) automatically injects small, valid Rust source-code mutations into functions and runs the test suite to uncover **missed mutants**—code paths executed by tests (high line coverage) whose behavior is never actually asserted ([cargo-mutants Changelog](https://mutants.rs/changelog.html), [awesome-cargo-install `27.1.0`](https://github.com/carlosferreyra/awesome-cargo-install)).

- **Locality-Optimized Execution (`26.0.0`)**:
  - Switched default execution from random shuffling to **deterministic source-tree order** (`--shuffle` opt-in) and switched default distributed **`--sharding`** from `round-robin` to **`slice`**, keeping consecutive mutations inside the same crate/module so incremental Cargo artifacts stay warm across mutants.
  - Added **copy-on-write reflinks** for scratch build-tree copies on Btrfs, XFS, and APFS (automatically falling back to regular copy; disabled on `musl` in `26.1.0`).
- **Higher-Signal Mutations & Reduced Noise (`26.0`–`26.2`)**:
  - Automatically skips any function decorated with attributes ending in `test` (e.g., `#[tokio::test]`, `#[sqlx::test]`), eliminating wasted mutation cycles on async/DB test helpers.
  - Stopped mutating `|=` and `&=` into `^=` (avoiding equivalent-mutant noise in zero-initialized bitmaps), added **struct-literal field deletion** for `..Default::default()` / `..base` expressions, and fixed `NonZeroUsize` mutants (`1.try_into().unwrap()` in `26.2.0`) so they compile as viable mutants instead of unviable noise.
- **CI Ergonomics & Telemetry (`25.3`–`26.2`)**:
  - Emits native **GitHub Actions structured annotations** (`--annotations=github`, auto-enabled under `GITHUB_ACTION`) flagging missed mutants inline on PRs.
  - Hardened `--in-diff` against non-UTF-8 non-Rust files, binary diffs, and pure git file moves (switching diff parsing to Flickzeug in `26.1.0`), added `--cargo-test-arg` (recommending `-Zunstable-options --fail-fast` on nightly), and included full mutation diffs in `mutants.json` plus `start_time`/`end_time` in `outcomes.json`.

## 2. Design Trade-offs & Failure Modes

- **Compute Cost on Large Workspaces**: Full-workspace mutation runs scale as `O(mutants × rebuild_and_test_time)`. On large Rust repos, running unscoped `cargo mutants` per PR is prohibitive; teams must pair **`--in-diff`** (PR-only changed lines) with **`--sharding=slice`** and **`cargo-nextest`** (or nightly `--fail-fast`).
- **Equivalent Mutants & Slow Tests**: Some surviving mutants are semantically equivalent (e.g., cache sizing heuristics or logging strings) and require targeted `#[mutants::skip]` annotations; flaky or timeout-prone tests inflate false-positive timeouts.
- **Complement vs. Kani / Miri**: `cargo-mutants` tests _specification completeness of unit/integration tests_, whereas **Kani** proves bounded mathematical invariants and **Miri** catches undefined behavior—all three target orthogonal defect classes.

## 3. Concrete Relevance to Our Projects (`developing-today/code`, `id`, `Fleet`, `Super`)

- **PR-Scoped Diff Mutation Gate**: Adding `cargo mutants --in-diff` (with `cargo-nextest` as the test runner and `--annotations=github`) on security-sensitive crates in `id` (AuthZ, sync state machines, cryptographic framing) catches silent test-assertion gaps in minutes rather than hours.
- **Homelab / NixOS Reflink Advantage**: Running nightly sharded mutation sweeps (`--sharding=slice`) on Btrfs/XFS homelab builders leverages `26.0.0`'s reflink tree copying for near-instant scratch workspaces.

## 4. Primary Citations & Links

1. [cargo-mutants Official Changelog (`25.3.0`–`26.2.0`)](https://mutants.rs/changelog.html)
2. [awesome-cargo-install Registry (`cargo-mutants 27.1.0`, Jun 2026)](https://github.com/carlosferreyra/awesome-cargo-install)
