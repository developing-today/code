# Cargo `cargo generate-lockfile`: Lockfile Creation, Full Rebuild Semantics, and Reproducibility Flags

- **Batch**: `21513-b207` (Track I, items `I271`-`I273`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [The Cargo Book -- `cargo generate-lockfile`](https://doc.rust-lang.org/cargo/commands/cargo-generate-lockfile.html)
  - [Arch Linux Manual -- `cargo-generate-lockfile(1)`](https://man.archlinux.org/man/cargo-generate-lockfile.1.en)

## 1. Resolution Semantics and Full-Rebuild Behavior (`I271`)

`cargo generate-lockfile` resolves the dependency graph for the current package or workspace and writes `Cargo.lock` without compiling any targets.

- **Fresh creation**: When no `Cargo.lock` is present, Cargo resolves all manifests in the workspace against configured registries and path/git sources and writes a complete lockfile.
- **Full rebuild on existing lockfile**: If `Cargo.lock` already exists, `cargo generate-lockfile` discards prior pinned versions and resolves every dependency to the latest compatible version allowed by `Cargo.toml` constraints.
- **Contrast with `cargo update`**: Use `cargo update -p <spec>` when upgrading a single crate or narrow dependency subtree while preserving existing pins; `cargo generate-lockfile` is intentionally global and non-selective.

## 2. Manifest, MSRV, and Time-Bounded Resolution Flags (`I272`)

Key CLI options documented for `cargo generate-lockfile`:

| Flag                                    | Role                                                                                                                                                 |
| --------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--manifest-path <PATH>`                | Target a specific `Cargo.toml` outside the current working directory.                                                                                |
| `--ignore-rust-version`                 | Bypass `package.rust-version` (MSRV) checks during dependency resolution.                                                                            |
| `--publish-time <yyyy-mm-ddThh:mm:ssZ>` | Restrict registry resolution to crate versions published on or before the given UTC timestamp (nightly/unstable resolution control where supported). |
| `--config KEY=VALUE`                    | Override Cargo configuration values for a single invocation without editing `.cargo/config.toml`.                                                    |
| `+toolchain`                            | Select an explicit rustup toolchain for resolver version parity.                                                                                     |

## 3. Offline and Enforcement Guards (`I273`)

Cargo's standard lockfile and network guards interact strictly with `cargo generate-lockfile`:

- `--offline` prevents network access to registries or remote git repositories, requiring all candidate metadata to already exist in the local Cargo cache.
- `--locked` asserts that `Cargo.lock` is already up to date and fails if resolution would modify it -- useful in CI verification gates to confirm no drift exists between `Cargo.toml` and `Cargo.lock`.
- `--frozen` combines `--locked` and `--offline`, guaranteeing zero network I/O and zero lockfile mutation.

## 4. Operational Guidance for Spec-Gen and CI Pipelines

- Never run bare `cargo generate-lockfile` on an already-locked workspace unless a full compatible refresh of every crate is intended.
- In air-gapped or reproducible build validation, pair `--frozen` with cached vendor/registry indices to detect undeclared manifest edits early.
  | Flag | Role |
  | --- | --- |
  | `--manifest-path <PATH>` | Target a specific `Cargo.toml` outside the current working directory. |
  | `--ignore-rust-version` | Bypass `package.rust-version` (MSRV) checks during dependency resolution. |
  | `--config KEY=VALUE` | Override Cargo configuration values for a single invocation without editing `.cargo/config.toml`. |
  | `+toolchain` | Select an explicit rustup toolchain for resolver version parity. |
