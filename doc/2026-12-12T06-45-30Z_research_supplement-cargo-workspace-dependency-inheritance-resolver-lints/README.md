# Track I Supplement (I61-I63): Cargo Workspace Dependency Inheritance, Root-Only Tables & Feature Unification

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Developer Experience, Testing, Build Systems & Tooling) -- `I61`, `I62`, `I63`
- **Created**: 2026-12-12T06:45:30Z

## 1. Scope & Motivation

Multi-crate Rust repositories quickly accumulate duplicate dependency versions,
inconsistent compiler lint settings, and redundant recompilations when each
member crate declares its own `Cargo.toml` versions and feature sets. Cargo
workspaces centralize resolution through a single `Cargo.lock`, shared `target/`
directory, and root inheritance tables (`[workspace.dependencies]`,
`[workspace.package]`, `[workspace.lints]`).

## 2. Root Manifest Architecture & Inheritance Rules (`I61`)

Per The Cargo Book (`Workspaces`):

- **Shared Resolution & Artifacts**: All workspace members share a single root
  `Cargo.lock` and a single `target/` output directory.
- **Root-Only Sections**: `[patch]`, `[replace]` (deprecated), and `[profile.*]`
  are **only recognized in the workspace root `Cargo.toml`** and are silently
  ignored if placed in member manifests.
- **Inheritable Root Tables**:
  - `[workspace.package]`: Shares `version`, `edition`, `license`, `repository`,
    `rust-version`, etc. via `edition.workspace = true`.
  - `[workspace.dependencies]`: Pins one canonical semver requirement (and base
    `default-features`) inherited by members via `serde = { workspace = true, features = ["derive"] }`.
  - `[workspace.lints]`: Enforces uniform `rustc` / `clippy` lint levels across
    every crate via `[lints] workspace = true`.

Primary references:

- The Cargo Book -- Workspaces Reference: https://doc.rust-lang.org/cargo/reference/workspaces.html

## 3. Feature Unification & Resolver v2/v3 Mechanics (`I62`)

- **Additive Features in Member Overrides**: When `[workspace.dependencies]`
  declares `default-features = false`, individual members can opt into only the
  features they need (e.g., `features = ["json"]`), avoiding pulling heavyweight
  optional features into lightweight crates.
- **Feature Unification Across Commands**: Running `cargo test --workspace`
  unifies features across all workspace members, whereas `cargo test -p crate-a`
  builds with only `crate-a`'s feature closure, causing Cargo to recompile shared
  dependencies under different feature hashes. Always set `resolver = "2"` (or
  `"3"` on Rust 2024) in virtual workspaces so dev-dependencies and build-script
  features do not leak into normal target builds.

## 4. Workspace Hygiene Guidelines for ID (`I63`)

1. **Declare Every Third-Party Crate in `[workspace.dependencies]`**: Prevent
   accidental multi-version duplication (`serde`, `tokio`, `tracing`) by having
   member crates inherit versions with `workspace = true` and `default-features = false`
   at the root where practical.
2. **Centralize Clippy & Rustc Policies in `[workspace.lints]`**: Ensure every
   member includes `[lints] workspace = true` so safety and async lints stay
   consistent across new crates.
3. **Keep `[profile.*]` and `[patch]` Strictly in the Root `Cargo.toml`**: Never
   leave ignored profile overrides inside member manifests.
