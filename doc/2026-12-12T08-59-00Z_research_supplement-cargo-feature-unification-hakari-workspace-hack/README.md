# Track I Supplement (I67-I69): Cargo Feature Unification (RFC 3692) & cargo-hakari Workspace-Hack

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Build Systems, CI/CD, Tooling, Packaging & Supply Chain) -- `I67`, `I68`, `I69`
- **Created**: 2026-12-12T08:59:00Z

## 1. Scope & Motivation

In large Rust workspaces, Cargo resolves dependency features based on the exact
subset of packages selected in each invocation (`cargo check -p foo`,
`cargo test -p bar`, `cargo build --workspace`). Switching between sub-crates
changes the unified feature set of shared dependencies (like `serde`, `tokio`,
or `syn`), invalidating Cargo's build cache and triggering repeated full
recompilations. `cargo-hakari` automates the `workspace-hack` pattern -- while
Cargo RFC 3692 explores native workspace feature-unification controls.

## 2. How Feature Unification Churn Happens & `cargo-hakari` Workflow (`I67`)

| Mechanism                                     | Behavior                                                                                                                                        | Benefit / Trade-Off                                                                                                     |
| --------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| **Default Cargo per-invocation unification**  | Unifies features only across the packages selected by `-p` / `--bin` / `--workspace`                                                            | Verifies per-crate feature sets, but causes heavy rebuild churn when switching commands                                 |
| **`cargo-hakari` `workspace-hack` crate**     | Generates a shared `workspace-hack/Cargo.toml` declaring the unified feature set of transitive dependencies; all workspace members depend on it | Eliminates feature-mismatch rebuilds (local `cargo check`/`build` speedups up to 100x on warm cache, ~1.7x+ cumulative) |
| **Cargo RFC 3692 (native unification modes)** | Proposes explicit user control so `-p foo` can either unify across `--workspace` or isolate per-package without a synthetic crate               | Long-term upstream replacement once stabilized; until then, `cargo-hakari` is the standard production tool              |

Primary references:

- `cargo-hakari` Documentation (usage, `Cargo.lock`, CI verification): https://docs.rs/cargo-hakari
- Rust RFC 3692 -- Feature Unification Control in Cargo Workspaces: https://github.com/rust-lang/rfcs/blob/master/text/3692-feature-unification.md

## 3. Operational Requirements & Caveats (`I68`)

- **Committed `Cargo.lock` Required**: `cargo-hakari` relies on a checked-in
  `Cargo.lock` (even in library-only workspaces) because patch releases of
  transitive dependencies can alter features or optional dependencies.
- **Feature-Isolation Blind Spot**: Because every member pulls in unified
  features via `workspace-hack`, a crate can accidentally compile locally while
  forgetting to declare a required feature in its own `Cargo.toml`. Verify
  standalone feature hygiene in CI (e.g., `cargo hakari disable-dep` /
  `cargo check --no-default-features` or `cargo-hack`).
- **Publishing Crates That Depend on `workspace-hack`**: Crates published to
  crates.io must either depend on a stub/empty published `workspace-hack`
  patched locally via `[patch.crates-io]` or strip the dependency during
  packaging.

## 4. Workspace Build-Performance Guidelines for ID (`I69`)

1. **Adopt `cargo-hakari` When Multi-Crate Build Churn Slows Local Iteration**:
   Initialize once (`cargo hakari init`), keep `Cargo.lock` committed, and gate
   PRs with `cargo hakari generate --diff` and `cargo hakari verify` in CI.
2. **Keep a Dedicated Feature-Hygiene Check in CI**: Periodically test
   individual crates without `workspace-hack` unification so missing direct
   feature declarations are caught before release.
3. **Track Cargo RFC 3692 Stabilization**: Plan to retire the synthetic
   `workspace-hack` crate once native workspace-wide feature unification lands
   in stable Cargo.
   | Mechanism | Behavior | Benefit / Trade-Off |
   | --- | --- | --- |
   | **Default Cargo per-invocation unification** | Unifies features only across the packages selected by `-p` / `--bin` / `--workspace` | Verifies per-crate feature sets, but causes heavy rebuild churn when switching commands |
   | **`cargo-hakari` `workspace-hack` crate** | Generates a shared `workspace-hack/Cargo.toml` declaring the unified feature set of transitive dependencies; all workspace members depend on it | Eliminates feature-mismatch rebuilds (local `cargo check`/`build` speedups up to 100x on warm cache, ~1.7x+ cumulative) |
   | **Cargo RFC 3692 (native unification modes)** | Proposes explicit user control so `-p foo` can either unify across `--workspace` or isolate per-package without a synthetic crate | Long-term upstream replacement once stabilized; until then, `cargo-hakari` is the standard production tool |
