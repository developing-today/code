# `cargo-semver-checks` v0.52.0 (2025–2026): Trustfall + Rustdoc JSON, 260+ Lints, Type Checking & Path to `cargo` Merge

- **Slug**: `cargo-semver-checks-v052-2025-2026-trustfall-rustdoc-json-type-lints-and-cargo-merge-2026`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2`
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related Catalog Items**:
  - [`cargo-semver-checks` v0.52 CI Gate for `developing-today/code` Workspace Crates (Starter)](./cargo-semver-checks-v052-ci-gate-for-developing-today-code-starter.md)
  - [`cargo-nextest` 0.9.150–0.9.152 & `RUSTSEC-2026-0412`](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
  - [Rust 1.90–1.92 Default `rust-lld` & Workspace Publish](./rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md)

## 1. Architecture & Rust 2026 Project Goal

**`cargo-semver-checks`** (created by Predrag Gruevski) is an automated SemVer breakage linter for Rust crates—now an official **Rust 2026 Project Goal** on the critical path toward merging directly into `cargo` itself for "fearless `cargo update`" ([Rust 2026 Goal](https://goals.rust-lang.org/2026/cargo-semver-checks.html), [Rust Goals #104](https://github.com/rust-lang/goals/issues/104)).

- **Trustfall + Rustdoc JSON Engine**: Rather than coupling to unstable internal `rustc` compiler APIs, `cargo-semver-checks` extracts public API metadata via **rustdoc JSON** (which changes far less frequently than `rustc` internals) and executes declarative **Trustfall** graph queries across baseline and current crate snapshots ([2025 Year in Review, Jan 2026](https://predr.ag/blog/cargo-semver-checks-2025-year-in-review/)).
- **2025–2026 Lint & Feature Growth (`v0.52.0`)**:
  - Closed 2025 with **242 lints** (adding 122 lints in a single year without doubling execution time), including sealed-trait + `#[doc(hidden)]` analysis and a dozen `#[target_feature]` lints after discovering a real Rust soundness bug on trait methods that prompted an upstream RFC ([2025 Year in Review](https://predr.ag/blog/cargo-semver-checks-2025-year-in-review/)).
  - **`v0.52.0` (2026)** merged **199 PRs** adding **20 new lints**, improving **250 existing lints** (fixing false positives and edge cases), shipping prebuilt **ARM64 Windows** binaries, supporting repository symlinks with `--baseline-rev`, and delivering effectively "day 1" SemVer lint support for upcoming Rust `1.99` language features ([Rust Goals #104](https://github.com/rust-lang/goals/issues/104)).

## 2. Known Limitations & 2026–2027 Engineering Frontiers

The maintainers openly document the two remaining hard blockers before merging into `cargo` ([2025 Year in Review](https://predr.ag/blog/cargo-semver-checks-2025-year-in-review/), [Rust Goals #104](https://github.com/rust-lang/goals/issues/104)):

1. **Type-Checking Inside Lints (Primary False-Negative Class)**: Historically, changing `pub fn example(x: i64)` to `pub fn example(x: String)` could slip past structural lints. In 2026, partial schema design for type info, human-readable rustdoc JSON type printing, and upstream rustdoc implied-bounds exposure (`rust#148379` for generic types, `impl Trait`, and associated types) are unlocking dozens of type-level and bound-level lints.
2. **Cross-Crate Linting (Primary False-Positive Class)**: Correctly resolving cross-crate `pub use` re-exports without exploding runtime or false positives is the top false-positive reducer in 2026.
3. **Nightly Rustdoc JSON Coupling**: Generating rustdoc JSON still relies on nightly/unstable format adapters (though `cargo-semver-checks` backports adapters across older rustdoc JSON versions to stay ergonomic on stable toolchains).

## 3. Concrete Relevance to Our Projects (`developing-today/code`, `id`, `Roc` Host Crates)

- **Multi-Crate Workspace Safety**: Running `cargo semver-checks --baseline-rev origin/main` in Nix CI guards shared internal/public library crates in `developing-today/code` (e.g., `id` core crates, ROC Arcade host ABI crates) against accidental signature, sealed-trait, or `#[target_feature]` breakages.
- **Symlink Support (`v0.52.0`)**: Native symlink support with `--baseline-rev` removes friction in Nix-managed repositories where flake/store symlinks exist in the workspace tree.

## 4. Primary Citations & Links

1. [Exponential growth continued — `cargo-semver-checks` 2025 Year in Review (Jan 2026)](https://predr.ag/blog/cargo-semver-checks-2025-year-in-review/)
2. [Rust 2026 Project Goal: Resolving `cargo-semver-checks` Blockers for Merging into Cargo](https://goals.rust-lang.org/2026/cargo-semver-checks.html)
3. [rust-lang/goals#104 — `cargo-semver-checks` Status Updates & `v0.52.0` Release Notes](https://github.com/rust-lang/goals/issues/104)
