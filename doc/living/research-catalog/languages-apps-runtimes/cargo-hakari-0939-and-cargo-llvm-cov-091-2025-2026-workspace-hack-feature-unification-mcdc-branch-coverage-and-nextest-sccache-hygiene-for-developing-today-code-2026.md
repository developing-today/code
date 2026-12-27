# `cargo-hakari` (`0.9.39`) & `cargo-llvm-cov` (`0.9.1`) (2025–2026): Workspace-Hack Feature Unification, Rust 2026 MC/DC Coverage, and `nextest`/`sccache` Hygiene

- **Status**: Living Research Reference (Lane 3 — Languages, Apps & Runtimes)
- **Last Verified**: 2026-12-26
- **Tracking**: `Refs #20785`
- **Batch**: `research-library-lane3-b099-v1`
- **Scope**: Multi-crate Rust workspace build-time and coverage engineering: **`cargo-hakari` `0.9.39`** / **`hakari` `0.18.0`** (Sep 19, 2026, `guppy`-driven transitive feature unification) and **`cargo-llvm-cov` `0.9.1`** (Sep 6, 2026, LLVM `-C instrument-coverage` + `cargo-nextest` + Rust 2026 `-Zcoverage-options=mcdc` Project Goal) for `developing-today/code` (`pkgs/id`, `fleet`, `super`, `atlas`, Nix, and `sccache` on R2).

## 1. Executive Summary

Large Rust workspaces routinely lose minutes of incremental compile time to **feature-set thrashing** (switching between `cargo test -p crate_a`, `cargo check -p crate_b`, and `--workspace` rebuilds shared transitive crates with slightly different feature masks) and to **coverage-instrumentation cache pollution** (when `-C instrument-coverage` flags invalidate normal dev or `sccache` artifacts). Two mature, Rust-2024-ready MIT/Apache-2.0 Cargo plugins anchor the late-2026 solution:

1. **`cargo-hakari` `0.9.39` & `hakari` `0.18.0` (September 19, 2026)** ([lib.rs/crates/cargo-hakari](https://lib.rs/crates/cargo-hakari); [lib.rs/crates/hakari](https://lib.rs/crates/hakari); [guppy-rs/guppy](https://github.com/guppy-rs/guppy)): Automates a `workspace-hack` crate via `guppy` fixpoint iteration across workspace members and platforms so every shared transitive dependency compiles with one unified feature set. Author-reported speedups reach up to `1.7x` cumulatively and up to `100x` on individual `cargo build`/`cargo check` switches (vendor/author claim — measure on `developing-today/code` before enforcing).
2. **`cargo-llvm-cov` `0.9.1` (September 6, 2026)** ([taiki-e/cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov); [CheckOps summary](https://checkops.com/tools/cargo-llvm-cov)): Drives `rustc -C instrument-coverage` directly with first-class `cargo llvm-cov nextest`, proc-macro UI test (`trybuild`), C/C++ linked code, and AFL fuzzer coverage. In 2026, the official **Rust Project Goal for MC/DC Coverage** ([goals.rust-lang.org/2026/mcdc-coverage-support](https://goals.rust-lang.org/2026/mcdc-coverage-support.html)) targets `-Zcoverage-options=mcdc` through `cargo llvm-cov` for safety-critical certification evidence.

## 2. Deep Dive: `cargo-hakari` (`0.9.39`) & Transitive Feature Unification

### 2.1 Why `[workspace.dependencies]` Alone Does Not Stop Rebuilds

A frequent misconception is that Cargo's `[workspace.dependencies]` replaces `workspace-hack`. In reality, `[workspace.dependencies]` only centralizes **direct** dependency declarations. If workspace crate `X` depends on `A` (which enables `C/foo`) and crate `Y` depends on `B` (which enables `C/bar`), then `C` is a **transitive** dependency not listed in `[workspace.dependencies]` — building `X`, `Y`, or `--workspace` still compiles `C` with three different feature sets and invalidates downstream `rlib`s ([r/rust discussion, Jul 2025](https://www.reddit.com/r/rust/comments/1m7yo0b/what_is_the_difference_between_the_cargo/)).

### 2.2 `hakari` Fixpoint Algorithm & CI Contract

`hakari` (`0.18.0`, Rayon-parallelized) runs three steps:

1. Simulates Cargo builds via `guppy` for every workspace package across configured host platforms under no-features, default-features, and all-features (`resolver = "2"` recommended).
2. Collects every dependency built with `>= 2` distinct feature sets into the `workspace-hack` map and iterates to a fixpoint (excluding structural cycles).
3. Serializes strictly between `### BEGIN HAKARI SECTION` and `### END HAKARI SECTION` inside `workspace-hack/Cargo.toml` (requires a checked-in `Cargo.lock` and LF line endings).

CI verification uses two read-only commands:

- `cargo hakari generate --diff` (fails if `workspace-hack/Cargo.toml` is stale)
- `cargo hakari manage-deps --dry-run` (fails if a new workspace crate forgot to depend on `workspace-hack`), plus `cargo hakari verify` to catch any residual multi-feature builds.

### 2.3 Known Limitations & Cross-Platform / Wasm / Android Caveats

- **No Cross-Compilation Simulation Yet**: `hakari`'s documented future work explicitly lists **simulating cross-compilations** and **platform-specific excludes** as unimplemented ([lib.rs/crates/hakari](https://lib.rs/crates/hakari)). In `developing-today/code` — which cross-compiles to Android (`aarch64-linux-android`) and Wasm (`wasm32-unknown-unknown` / `wasm32-wasip2`) — unifying desktop-only features into a Wasm/Android crate can accidentally pull in non-Wasm or `std`-only features unless Wasm/Android crates are excluded from `hakari` management or split into separate workspaces.
- **`panic = "abort"` Boundary**: Proc-macro crates always compile with `panic = "unwind"`, so release/embedded profiles using `panic = "abort"` still build proc-macro dependency subgraphs separately from target crates.
- **Downstream Git/Path Consumers**: Any workspace depended on as a Git/path dependency needs a `[patch]` directive (stubbing `workspace-hack` to an empty crate) so external consumers don't inherit the entire unified feature union.

## 3. Deep Dive: `cargo-llvm-cov` (`0.9.1`) & Rust 2026 MC/DC Goal

### 3.1 Architecture, `nextest` Integration & Formats

`cargo-llvm-cov` (requires `rustc 1.87+` to install, runs on `Cargo 1.60+`, requires `llvm-tools-preview`) configures `RUSTFLAGS="-C instrument-coverage"` and `LLVM_PROFILE_FILE` without adding wrapper layers between `rustc` and `cargo`:

- **First-Class `cargo nextest`**: `cargo llvm-cov nextest` (or `eval "$(cargo llvm-cov show-env --export-prefix)"` + `cargo nextest run` + `cargo llvm-cov report`) isolates per-test processes and merges `.profraw` files cleanly into HTML, LCOV, JSON, Cobertura, or Codecov reports.
- **Advanced Coverage Targets**: Supports proc-macro UI tests (`trybuild`, `ui_test`), C/C++ code linked via `cc`/FFI, killed processes, and AFL fuzzing corpora; automatically excludes `tests/`, `tests.rs`, `*_tests.rs`, and `*-tests.rs` from coverage denominators.
- **Nightly-Gated Capabilities**: Branch coverage (`#8`), doc-test coverage (`#2`, requiring `--doctests` on both `show-env` and `report`), and **MC/DC (`-Zcoverage-options=mcdc`)** per the [Rust 2026 MC/DC Project Goal](https://goals.rust-lang.org/2026/mcdc-coverage-support.html).

### 3.2 Platform & Cache-Hygiene Caveats

- **Windows Target Gaps**: `{x86_64,i686}-pc-windows-msvc` and `{x86_64,aarch64}-pc-windows-gnullvm` work; `x86_64-pc-windows-gnu` (`rust-lang/rust#111098`) and `aarch64-pc-windows-msvc` (`rust-lang/rust#150123`) remain broken under default setup ([taiki-e/cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov)).
- **Isolate Coverage Target Dir & `sccache`**: Always keep `cargo-llvm-cov` on its own target directory (`target/llvm-cov-target`, the default) and disable `sccache` writes during instrumented runs if CI storage is tight, so `-C instrument-coverage` object files do not evict hot non-instrumented `sccache` entries on Cloudflare R2.

## 4. Comparison Matrix: Rust Workspace Build & Coverage Tools (Late 2026)

| Tool (Late-2026 Version)                      | Primary Problem Solved                                                   | Stable vs. Nightly                                     | Cross-Compile / Wasm / Android Fit                                      | CI / Nix / `sccache` Impact                                                           |
| :-------------------------------------------- | :----------------------------------------------------------------------- | :----------------------------------------------------- | :---------------------------------------------------------------------- | :------------------------------------------------------------------------------------ |
| **`cargo-hakari` `0.9.39`** (`hakari 0.18.0`) | Eliminates transitive feature-set rebuilds across multi-crate workspaces | Stable (`Rust 2024`)                                   | Host-only simulation; exclude Wasm/Android-only crates from unification | Increases `sccache` hit rate across CI jobs; adds `generate --diff` check             |
| **`cargo-hack` `0.6.48` + `cargo-machete`**   | Verifies feature powersets & prunes unused deps (inverse of `hakari`)    | Stable                                                 | Full target support                                                     | Essential counterbalance so `workspace-hack` does not mask missing per-crate features |
| **`cargo-llvm-cov` `0.9.1`**                  | Source-based line/region/branch/MC/DC coverage + `nextest`               | Stable (line/region); Nightly (branch, doctest, MC/DC) | Linux/macOS/Windows MSVC+gnullvm; host-side unit/FFI coverage           | Uses isolated `target/llvm-cov-target`; keep separate from normal `sccache` budget    |
| **`cargo-nextest` `0.9.152`**                 | Process-isolated parallel test runner, sharding, Perfetto export         | Stable                                                 | Native host + cross-runner                                              | Pairs directly with `cargo llvm-cov nextest` for fast sharded coverage                |

## 5. Concrete Recommendations for `developing-today/code`

1. **Conditional Adoption of `cargo-hakari`**: Only introduce a `workspace-hack` crate if `cargo-hakari` is scoped strictly to native host server/CLI crates (`pkgs/id` native, `fleet`, `super`), explicitly excluding `wasm32` and Android-targeted crates so desktop features never leak into mobile/Wasm builds — and always keep `cargo-hack --each-feature` in CI so `workspace-hack` never hides missing feature declarations in individual `Cargo.toml` files.
2. **Standardize Coverage on `cargo llvm-cov nextest`**: Pair `cargo-llvm-cov 0.9.1` with `cargo-nextest` in a dedicated CI job (writing LCOV/JSON summaries, isolated `target/llvm-cov-target`, `llvm-tools-preview` pinned in the Nix devShell), and track `-Zcoverage-options=mcdc` for high-assurance `pkgs/id` auth/crypto/operation-gate modules.

## 6. Related Catalog Entries (Verified Siblings)

- [`cargo-nextest` 0.9.152: Process Isolation, Record/Replay, Perfetto, and RUSTSEC-2026-0412](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
- [`cargo-hack` 0.6.48, `cargo minimal-versions`, and `cargo-machete`: Feature Powerset, MSRV, and Dependency Hygiene](./cargo-hack-0648-cargo-minimal-versions-and-cargo-machete-feature-powerset-msrv-and-dependency-hygiene-for-developing-today-code-2026.md)
- [`sccache` 0.20–0.22 (Dec 2026): Rust Proc-Macro Caching, ThinLTO, Git Worktrees, and Cloudflare R2 Nix Builds](./sccache-020-to-022-dec-2026-rust-proc-macro-caching-thinlto-git-worktrees-and-cloudflare-r2-nix-builds-2026.md)
- [`cargo-deny` 0.21–0.22.3 & `cargo-vet` (2026): Rust Supply Chain, Expiry Waivers, and Safe I/O Limits](./cargo-deny-021-to-0223-and-cargo-vet-2026-rust-supply-chain-expiry-waivers-audit-feed-lag-and-safe-io-limits-2026.md)
- [`cargo-semver-checks` v0.52 (2025–2026): Trustfall, `rustdoc` JSON Type Lints, and Cargo Merge](./cargo-semver-checks-v052-2025-2026-trustfall-rustdoc-json-type-lints-and-cargo-merge-2026.md)
- [`wild` Linker & `libwild` (2025–2026): Rust Linker Default, Wasm Linker, Plugin LTO, vs. `mold` and `lld`](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)

## 7. Primary Sources (Verified 2026-12-26)

| Source                                              | Verified Details                                                                                                                      | URL                                                                                      |
| :-------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------ | :--------------------------------------------------------------------------------------- |
| Lib.rs `cargo-hakari`                               | `0.9.39` (Sep 19, 2026), Rust 2024, `generate --diff`, `manage-deps --dry-run`, `verify`, `Cargo.lock` requirement                    | https://lib.rs/crates/cargo-hakari                                                       |
| Lib.rs `hakari`                                     | `0.18.0` (Sep 19, 2026), `guppy` + Rayon fixpoint algorithm, structural excludes, unimplemented cross-compile simulation              | https://lib.rs/crates/hakari                                                             |
| `guppy-rs/guppy` Repository                         | Cargo dependency graph engine powering `hakari`                                                                                       | https://github.com/guppy-rs/guppy                                                        |
| `taiki-e/cargo-llvm-cov` Repository                 | `-C instrument-coverage`, `nextest`, `show-env`, `trybuild`, C/C++, AFL, `rustc 1.87+`, Windows target caveats (`#111098`, `#150123`) | https://github.com/taiki-e/cargo-llvm-cov                                                |
| CheckOps `cargo-llvm-cov` Summary                   | `0.9.1` (Sep 6, 2026), MIT/Apache-2.0, `llvm-tools-preview`, output formats                                                           | https://checkops.com/tools/cargo-llvm-cov                                                |
| Rust 2026 Project Goal: MC/DC Coverage              | `-Zcoverage-options=mcdc` via `cargo llvm-cov` for certification evidence                                                             | https://goals.rust-lang.org/2026/mcdc-coverage-support.html                              |
| r/rust Workspace-Hack vs `[workspace.dependencies]` | Transitive indirect dependency feature unification & `panic=abort` proc-macro boundary                                                | https://www.reddit.com/r/rust/comments/1m7yo0b/what_is_the_difference_between_the_cargo/ |
