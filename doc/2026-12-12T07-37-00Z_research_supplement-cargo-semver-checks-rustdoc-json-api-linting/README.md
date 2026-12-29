# Track I Supplement (I64-I66): cargo-semver-checks -- Rustdoc JSON SemVer Linting, Baselines & CI Gating

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Build Systems, CI/CD, Tooling, Packaging & Supply Chain) -- `I64`, `I65`, `I66`
- **Created**: 2026-12-12T07:37:00Z

## 1. Scope & Motivation

Accidental SemVer breaks in Rust library crates -- such as removing a `#[non_exhaustive]`
attribute, dropping an auto-trait (`Send`/`Sync`), adding a required trait method,
or changing a public struct's constructibility -- frequently slip past code review
and break downstream builds on `cargo update`. `cargo-semver-checks` automates
public API compatibility auditing by running declarative Trustfall lint queries
over `rustdoc` JSON output for both the current crate and a baseline.

## 2. Architecture, Baselines & Exit Codes (`I64`)

| Capability                          | Behavior                                                                                                                              | Operational Detail                                                                                                                         |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| **Rustdoc JSON + Trustfall Engine** | Compares current and baseline `rustdoc` JSON schemas via declarative lint queries                                                     | Inspects public API metadata faster than compiling downstream test suites; distinguishes API linting from raw diffing (`cargo-public-api`) |
| **Baseline Selection Flags**        | Supports `--baseline-version <X.Y.Z>`, `--baseline-rev <REV>`, `--baseline-root <DIR>`, and pre-generated `--baseline-rustdoc <JSON>` | Works for both crates.io-published libraries (sparse index) and private/unpublished workspace crates (`--baseline-rev origin/main`)        |
| **Distinct Exit Codes**             | Exit `0` = pass; exit `100` = deny-level SemVer violation; exit `101` = execution/tool error                                          | Lets CI separate genuine API breaks from toolchain or rustdoc-format failures                                                              |
| **Feature & Target Awareness**      | Supports `--workspace`, `-p`/`--package`, `--exclude`, and `--target` / feature flags                                                 | Avoids false passes on platform-gated or optional-feature public APIs                                                                      |

Primary references:

- `cargo-semver-checks` Repository & Architecture: https://github.com/obi1kenobi/cargo-semver-checks
- `cargo-semver-checks` Releases (exit codes, MSRV, rustdoc JSON versions, `--baseline-rev`): https://github.com/obi1kenobi/cargo-semver-checks/releases

## 3. Known Blind Spots & CI Integration Constraints (`I65`)

- **Rustdoc JSON Version Coupling**: `rustdoc` JSON format versions evolve with
  each Rust release; keep `cargo-semver-checks` updated in CI (e.g., via
  `cargo-binstall` or pinned action versions) so its `trustfall_rustdoc` parser
  matches the workspace Rust toolchain.
- **What Static Rustdoc Linting Cannot Catch**: Runtime behavioral changes,
  trait coherence / blanket-impl conflicts across downstream crates, macro
  expansion edge cases, and MSRV bumps still require explicit review and
  integration tests.
- **Unpublished Internal Crates**: Workspace crates with `publish = false` have
  no crates.io baseline; pass `--baseline-rev <tag-or-main>` to lint PRs against
  the last release tag or default branch.

## 4. Release-Engineering Guidelines for ID (`I66`)

1. **Gate Public Crate PRs & Releases with `cargo semver-checks`**: Run
   `cargo semver-checks check-release` in CI against the latest published version
   (or `--baseline-rev` for internal SDK crates) and fail merges on exit code `100`.
2. **Test Across Feature Matrix & Target Triples**: Run SemVer checks with
   `--all-features` and key target triples so cfg-gated public items are audited.
3. **Pair with Contract Tests for Behavioral Compatibility**: Treat
   `cargo-semver-checks` as a fast structural gate alongside behavioral
   conformance tests and explicit MSRV checks.
   | Capability | Behavior | Operational Detail |
   | --- | --- | --- |
   | **Rustdoc JSON + Trustfall Engine** | Compares current and baseline `rustdoc` JSON schemas via declarative lint queries | Inspects public API metadata faster than compiling downstream test suites; distinguishes API linting from raw diffing (`cargo-public-api`) |
   | **Baseline Selection Flags** | Supports `--baseline-version <X.Y.Z>`, `--baseline-rev <REV>`, `--baseline-root <DIR>`, and pre-generated `--baseline-rustdoc <JSON>` | Works for both crates.io-published libraries (sparse index) and private/unpublished workspace crates (`--baseline-rev origin/main`) |
   | **Distinct Exit Codes** | Exit `0` = pass; exit `100` = deny-level SemVer violation; exit `101` = execution/tool error | Lets CI separate genuine API breaks from toolchain or rustdoc-format failures |
   | **Feature & Target Awareness** | Supports `--workspace`, `-p`/`--package`, `--exclude`, and `--target` / feature flags | Avoids false passes on platform-gated or optional-feature public APIs |
