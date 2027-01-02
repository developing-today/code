# `release-plz` (2025–2026): Automated Rust Workspace Release PRs, `cargo-semver-checks` + `git-cliff 2.11`, Git-Only Private Monorepo Mode & Detached-HEAD CI Fixes vs. `cargo-dist 0.34` for `developing-today/code`

- **Catalog lane**: Languages, Apps & Runtimes (Lane 3)
- **Batch**: `research-library-lane3-b201-v1`
- **Status**: `r2` deep-dive reference (verified against `MarcoIeni/release-plz` `CHANGELOG.md` through PR `#3091`, `release-plz.dev`, `release-plz/release-plz#2501`, and `cargo-mutants` changelog as of December 2026)
- **Scope**: **`release-plz` (2025–2026)** — Rust workspace release automation orchestrating **`cargo-semver-checks`**, **`git-cliff 2.11`**, `Cargo.toml`/`Cargo.lock` bumps, git-only private releases (`#3054`–`#3058`), `rlib`/`dylib` & private-crate SemVer checks (`#3067`, `#3070`), and detached-HEAD CI fixes (`#3072`, `#3074`) — paired with [`cargo-semver-checks v0.52`](./cargo-semver-checks-v052-2025-2026-trustfall-rustdoc-json-type-lints-and-cargo-merge-2026.md), [`cargo-dist 0.29`–`0.34`](./cargo-dist-029-to-034-2025-2026-astral-fork-merge-dist-linkage-abi-auditing-ci-release-pipelines-and-vs-nix-r2-for-developing-today-code-2026.md), and [Layered Rust Supply-Chain CI (`cargo-deny 0.22.3` + `cargo-vet`)](./layered-rust-supply-chain-ci-cargo-deny-0223-selective-cargo-vet-and-cargo-auditable-for-developing-today-code-2026.md) for **`developing-today/code`**, **`id`**, and **`fleet`**.

---

## 1. Executive Summary & Architectural Verdict

Managing releases across a multi-crate Rust monorepo (`id`, `fleet`, `super`, `launchpad`) requires separating **version/changelog/tag orchestration** from **cross-platform binary packaging**. **`release-plz`** solves the first half via a two-stage Release-PR workflow ([`release-plz.dev`](https://release-plz.dev/)):

1. **`release-plz update`**: Computes next SemVer versions from Conventional Commits _and_ **`cargo-semver-checks`** breaking-change detection, updates `CHANGELOG.md` via **`git-cliff 2.11`** (Keep a Changelog format), bumps `Cargo.toml`/`Cargo.lock`, and opens/updates a Release PR.
2. **`release-plz release`**: Once the Release PR merges, tags the commit, creates GitHub/Gitea/GitLab releases, and optionally publishes to `crates.io`—at which point **`cargo-dist 0.34`** (or Nix release workflows) triggers on the git tag to build/attest binaries.

Recent **2025–2026 upstream improvements** (`MarcoIeni/release-plz` through `#3091`) directly address monorepo and private-crate pain points ([`release-plz CHANGELOG.md`](https://github.com/MarcoIeni/release-plz/blob/main/CHANGELOG.md)):

- **Git-Only Private Monorepo Support (`#3054`–`#3058`, `#2596`)**: Releases private workspace crates without touching `crates.io`, reconstructs git-only releases without building crate tarballs (`#3058`), scopes `Cargo.lock` comparisons to packaged dependencies (`#3057`), and propagates versionless git-only dependency updates (`#3055`).
- **Expanded SemVer Coverage (`#3067`, `#3070`)**: Runs `cargo-semver-checks` on private workspace libraries (`#3067`) and `rlib`/`dylib` targets (`#3070`), plus surfaces breaking-change summaries directly in Release PR bodies (`#2055`).
- **Detached-HEAD CI Fixes (`#3072`, `#3074`)**: Both `release-plz update` and `release-plz release` now work cleanly on detached-HEAD CI checkouts (eliminating a longstanding GitHub Actions PR friction point).

For **`developing-today/code`**:

- **Pair `release-plz` (git-only mode + `cargo-semver-checks`) with Nix / `cargo-dist 0.34`**: Let `release-plz` own version bumps, `git-cliff` changelogs, SemVer enforcement, and git tags; let Nix/Flakes + `cargo-dist` own hermetic binary builds and attestations.
- **Audit Workspace Dev-Dependency Cycles Up Front**: `release-plz` enforces stricter circular-dependency checks than Cargo itself (e.g., dev-dep cycles through aggregator crates fail `release-plz` even when `cargo test` passes, per [`release-plz#2501`](https://github.com/release-plz/release-plz/issues/2501)).

---

## 2. Comparison Matrix: Rust Release & Packaging Pipeline Roles (2026)

| Tool                            | Primary Responsibility                                                                  | SemVer Breaking-Change Check                                         | Private / Git-Only Monorepo       | Role in `developing-today/code`                        |
| :------------------------------ | :-------------------------------------------------------------------------------------- | :------------------------------------------------------------------- | :-------------------------------- | :----------------------------------------------------- |
| **`release-plz`**               | Version bumps, `git-cliff` changelogs, Release PRs, tags & optional `crates.io` publish | **Built-in** (`cargo-semver-checks`, incl. private & `rlib`/`dylib`) | **First-class** (`#3054`–`#3058`) | **Release orchestrator** (tag & changelog owner)       |
| **`cargo-dist 0.34`**           | Cross-platform release binaries, installers & linkage/ABI audits                        | None                                                                 | Yes (tag-triggered)               | **Binary packager** triggered by `release-plz` tags    |
| **`cargo-semver-checks v0.52`** | Standalone Trustfall `rustdoc`-JSON API compatibility linter                            | **Core engine**                                                      | Yes                               | Direct PR CI gate + embedded inside `release-plz`      |
| **Nix Flakes / Crane**          | Hermetic reproducible builds & binary caching                                           | None                                                                 | Yes                               | **Canonical build & deploy backend** for `fleet`/Talos |

---

## 3. Sources & References

1. [`release-plz.dev` — Official Documentation](https://release-plz.dev/) — Verified `release-plz update` / `release` Release-PR architecture, `git-cliff` changelog integration, and `cargo-semver-checks` SemVer bumping.
2. [GitHub — `MarcoIeni/release-plz` `CHANGELOG.md`](https://github.com/MarcoIeni/release-plz/blob/main/CHANGELOG.md) — Verified detached-HEAD fixes (`#3072`, `#3074`), `rlib`/`dylib` & private-workspace SemVer checks (`#3070`, `#3067`), git-only archive-free reconstruction (`#3058`), `git-cliff 2.11` (`#2537`), and Cargo `0.97` (`#2869`).
3. [GitHub — `release-plz/release-plz#2501`](https://github.com/release-plz/release-plz/issues/2501) — Verified stricter workspace circular dev-dependency checks than Cargo and PR-level verification considerations.
4. [`cargo-mutants` Changelog (Jan–Jun 2026)](https://mutants.rs/changelog.html) — Verified production adoption of `release-plz` in `26.1.0`.

### Related Sibling Catalog References

- [`cargo-semver-checks v0.52` (2025–2026): Trustfall `rustdoc`-JSON Type Lints & Cargo Merge](./cargo-semver-checks-v052-2025-2026-trustfall-rustdoc-json-type-lints-and-cargo-merge-2026.md)
- [`cargo-dist 0.29`–`0.34` (2025–2026): Astral Fork Merge, Linkage ABI Auditing & CI Pipelines vs. Nix](./cargo-dist-029-to-034-2025-2026-astral-fork-merge-dist-linkage-abi-auditing-ci-release-pipelines-and-vs-nix-r2-for-developing-today-code-2026.md)
- [Layered Rust Supply-Chain CI (`cargo-deny 0.22.3`, Selective `cargo-vet` & `cargo-auditable`)](./layered-rust-supply-chain-ci-cargo-deny-0223-selective-cargo-vet-and-cargo-auditable-for-developing-today-code-2026.md)
