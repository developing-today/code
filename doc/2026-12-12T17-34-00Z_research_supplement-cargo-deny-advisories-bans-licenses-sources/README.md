# Track I Supplement (I91-I93): cargo-deny Supply-Chain Linting (advisories, bans, licenses, sources)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Rust & Cargo Build/Packaging Tooling) -- `I91`, `I92`, `I93`
- **Created**: 2026-12-12T17:34:00Z

## 1. Scope & Motivation

Rust workspaces routinely pull in hundreds of transitive crates from
`crates.io`, git repositories, or private registries. `cargo-deny` enforces
declarative dependency-graph policies via a single `deny.toml` file across
four independent checks -- security advisories, crate bans/duplicates, SPDX
licenses, and allowed crate sources -- catching supply-chain regressions in CI
before merge.

## 2. The Four `cargo-deny` Checks (`I91`)

| Check Subcommand                  | Primary Enforcement Goal                                                                                           | Key `deny.toml` Controls                                                                                                    |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------- |
| **`cargo deny check advisories`** | Flags known security vulnerabilities and unmaintained crates against the RustSec advisory database (or custom DBs) | `version = 2`, `unmaintained = "workspace"` (error only on direct workspace deps), `ignore = [...]`                         |
| **`cargo deny check bans`**       | Blocks forbidden crates, detects multiple versions of the same crate, and forbids wildcard (`*`) dependencies      | `multiple-versions = "deny" \| "warn"`, `wildcards = "deny"`, `allow-wildcard-paths = true`, `deny = [...]`, `skip = [...]` |
| **`cargo deny check licenses`**   | Verifies every crate matches an approved SPDX license allowlist                                                    | `version = 2`, `allow = ["Apache-2.0", "MIT", ...]`, `confidence-threshold = 0.9`, `[licenses.private] ignore = true`       |
| **`cargo deny check sources`**    | Restricts dependency resolution to trusted registries and git origins                                              | `unknown-registry = "deny"`, `unknown-git = "deny"`, `allow-registry = ["https://github.com/rust-lang/crates.io-index"]`    |

## 3. Graph Resolution & Workspace Configuration (`I92`)

- **Full-Feature Coverage**: Set `[graph] all-features = true` (or pass
  `--all-features`) so optional dependencies gated behind non-default Cargo
  features are still audited for licenses, advisories, and banned crates.
- **Duplicate Crate Hygiene**: `multiple-versions = "warn"` or `"deny"`
  surfaces diamond-dependency version splits (e.g., two major versions of `syn`
  or `http`) that inflate compile times and binary sizes, using
  `highlight = "simplest-path"` to pinpoint the introducing dependency edge.

## 4. CI Integration & Advisory Churn Management (`I93`)

- **Separating Deterministic vs External-DB Checks**:
  - Run `cargo deny check bans licenses sources` as a strict blocking check on
    pull requests touching `Cargo.toml`, `Cargo.lock`, or `deny.toml`.
  - Run `cargo deny check advisories` on a scheduled workflow (or in a separate
    PR matrix job) so a newly published upstream RustSec advisory does not
    unexpectedly stall unrelated hotfix merges while still alerting maintainers.
- **Reproducible Tool Installation**: Install pinned releases with
  `cargo install --locked cargo-deny` or use the versioned
  `EmbarkStudios/cargo-deny-action` GitHub Action.

## 5. Primary References

- EmbarkStudios `cargo-deny` Repository & Quickstart:
  https://github.com/embarkstudios/cargo-deny
- `cargo-deny` Book -- Advisories Check:
  https://embarkstudios.github.io/cargo-deny/checks/advisories/index.html
- `cargo-deny` Book -- Bans Configuration Reference:
  https://embarkstudios.github.io/cargo-deny/checks/bans/cfg.html
  | Check Subcommand | Primary Enforcement Goal | Key `deny.toml` Controls |
  | --- | --- | --- |
  | **`cargo deny check advisories`** | Flags known security vulnerabilities and unmaintained crates against the RustSec advisory database (or custom DBs) | `version = 2`, `unmaintained = "workspace"` (error only on direct workspace deps), `ignore = [...]` |
  | **`cargo deny check bans`** | Blocks forbidden crates, detects multiple versions of the same crate, and forbids wildcard (`*`) dependencies | `multiple-versions = "deny" \| "warn"`, `wildcards = "deny"`, `allow-wildcard-paths = true`, `deny = [...]`, `skip = [...]` |
  | **`cargo deny check licenses`** | Verifies every crate matches an approved SPDX license allowlist | `version = 2`, `allow = ["Apache-2.0", "MIT", ...]`, `confidence-threshold = 0.9`, `[licenses.private] ignore = true` |
  | **`cargo deny check sources`** | Restricts dependency resolution to trusted registries and git origins | `unknown-registry = "deny"`, `unknown-git = "deny"`, `allow-registry = ["https://github.com/rust-lang/crates.io-index"]` |
