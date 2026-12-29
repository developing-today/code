# Cargo 1.100 Dependency Cooldowns, Built-in Lints, and CI Hygiene Controls

- **Batch**: `21513-b241` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I316`-`I318`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Scope and Motivation

Recent Cargo releases (Rust 1.97 through Rust 1.100) promoted supply-chain and manifest hygiene controls from external third-party wrappers into first-party Cargo configuration. This supplement documents the mechanics, configuration keys, and lockfile interactions for minimum publish age cooldowns (RFC 3923), `[lints.cargo]` built-in manifest lints (`cargo::unused_dependencies`), `build.warnings` CI enforcement, `resolver.lockfile-path`, and `cargo-install` default lockfile semantics.

## 2. Dependency Cooldowns (RFC 3923)

Cargo 1.100 stabilized minimum publish age configurations -- commonly called dependency cooldowns -- after nightly testing under `-Zmin-publish-age` in Cargo 1.98:

```toml
# .cargo/config.toml
[registry]
global-min-publish-age = "3 days"
```

### Resolution and Lockfile Rules

1. **Skip window**: When `registry.global-min-publish-age` is configured, the Cargo dependency resolver ignores registry crate versions published more recently than the configured age threshold.
2. **`Cargo.lock` exemption**: Versions already recorded in `Cargo.lock` remain selectable regardless of publish age. This ensures reproducible builds and avoids breaking already-vetted lockfiles while blocking automatic adoption of brand-new releases during `cargo update` or fresh dependency resolution.
3. **Emergency bypass planning**: Teams adopting a shared cooldown window in `.cargo/config.toml` should document an explicit override path for urgent security patches when a newly published fix is needed inside the cooldown window.

## 3. Cargo's Native Linting System (`[lints.cargo]`)

Cargo 1.100 introduced its own lint table alongside compiler and Clippy lints (`[lints.rust]`, `[lints.clippy]`), migrating selected Cargo warnings into configurable manifest lints:

```toml
# Cargo.toml
[lints.cargo]
unused_dependencies = "deny"
```

- **`cargo::unused_dependencies`**: Built-in unused dependency check directly in Cargo, allowing manifest hygiene to be enforced with the same `allow`/`warn`/`deny` controls used for compiler diagnostics.
- **Rollout pattern**: Enable `unused_dependencies = "warn"` first across a full-workspace check (`cargo check --workspace --all-targets`) to audit feature-gated or target-specific crates before promoting to `"deny"`.

## 4. Complementary CI and Build Controls (Cargo 1.97-1.100)

| Setting / Behavior                       | Release     | Role in CI and Build Pipelines                                                                                                                                                              |
| ---------------------------------------- | ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `build.warnings = "deny"`                | Cargo 1.97+ | Controls how lint warnings from local packages are treated without passing `-Dwarnings` via `RUSTFLAGS` (which can break upstream dependencies or cache keys).                              |
| `resolver.lockfile-path`                 | Cargo 1.97+ | Specifies an alternate path for `Cargo.lock` during resolution, supporting read-only source trees and hermetic build mounts.                                                                |
| `cargo-install` lockfile default         | Cargo 1.100 | Uses the lockfile packaged inside the `.crate` tarball by default; `--locked` in `cargo install` becomes a no-op.                                                                           |
| Intermediate build artifact layout       | Cargo 1.100 | Internal build directory layout changed; external tooling must consume Cargo JSON messages (`--message-format=json`) instead of hard-coding target directory paths.                         |
| Edition 2024 `default-features` override | Cargo 1.99+ | Workspace members on Edition 2024+ can set `dep = { workspace = true, default-features = false }` to disable default features even when `[workspace.dependencies]` enables them (RFC 3945). |

## 5. Verification Checklist for Adopting Workspaces

1. Pin the toolchain to Rust 1.100+ and audit `.cargo/config.toml` for `[registry] global-min-publish-age`.
2. Replace `RUSTFLAGS="-Dwarnings"` in CI with `[build] warnings = "deny"` to keep local warning enforcement decoupled from dependency compilation.
3. Run `cargo check --workspace --all-targets` with `[lints.cargo] unused_dependencies = "warn"`, prune stale dependencies, then promote to `"deny"`.
4. Audit CI and helper scripts for assumptions about intermediate `target/` paths and switch to `cargo metadata` / `--message-format=json`.

## 6. Sources

- Rust Release Notes (Rust 1.97-1.100 Cargo entries): https://doc.rust-lang.org/releases.html
- Rust GitHub Releases Archive: https://github.com/rust-lang/rust/releases
- The Cargo Book -- Configuration Reference: https://doc.rust-lang.org/cargo/reference/config.html
  | Setting / Behavior | Release | Role in CI and Build Pipelines |
  | --- | --- | --- |
  | `build.warnings = "deny"` | Cargo 1.97+ | Controls how lint warnings from local packages are treated without passing `-Dwarnings` via `RUSTFLAGS` (which can break upstream dependencies or cache keys). |
  | `resolver.lockfile-path` | Cargo 1.97+ | Specifies an alternate path for `Cargo.lock` during resolution, supporting read-only source trees and hermetic build mounts. |
  | `cargo-install` lockfile default | Cargo 1.100 | Uses the lockfile packaged inside the `.crate` tarball by default; `--locked` in `cargo install` becomes a no-op. |
  | Intermediate build artifact layout | Cargo 1.100 | Internal build directory layout changed; external tooling must consume Cargo JSON messages (`--message-format=json`) instead of hard-coding target directory paths. |
