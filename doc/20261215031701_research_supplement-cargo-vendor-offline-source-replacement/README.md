# Research Supplement: Cargo `cargo vendor` -- Offline Source Replacement & Determinism

- **Batch**: `21513-b187` (`code-producer-seat`)
- **Track / Cells**: Track I (`I244`-`I246`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [The Cargo Book: `cargo vendor`](https://doc.rust-lang.org/cargo/commands/cargo-vendor.html) and the [`cargo-vendor(1)` manual page](https://man.archlinux.org/man/cargo-vendor.1.en), covering deterministic local vendoring of `crates.io` and git dependencies for air-gapped or reproducible builds.

## 2. Vendoring Workflow & Source Replacement (`I244`)

- **Localizing remote sources**: `cargo vendor [path]` copies every remote `crates.io` and git dependency resolved by the workspace into `<path>` (default `vendor/`) and prints the `[source.*]` TOML configuration snippet to stdout for redirection into `.cargo/config.toml`.
- **Multi-manifest synchronization (`-s` / `--sync`)**: Passing `-s <path/to/Cargo.toml>` (repeatable) merges dependencies from additional workspaces or manifests into a single shared vendor directory.
- **Directory versioning (`--versioned-dirs`)**: By default, Cargo appends version numbers to vendored directory names only when multiple versions of the same crate coexist. Enabling `--versioned-dirs` versions every directory unconditionally, simplifying VCS history tracking and accelerating re-vendoring diffs.

## 3. Source Config, Locking, & Offline Enforcement (`I245`)

- **`--respect-source-config` & `--no-delete`**: By default, `cargo vendor` ignores existing `[source]` replacement sections in `.cargo/config.toml` and prunes stale crates from the target directory; pass `--respect-source-config` to honor mirror/registry overrides during download and `--no-delete` to preserve existing files.
- **`--locked`, `--offline`, and `--frozen`**: `--locked` fails if `Cargo.lock` is missing or requires updates; `--offline` forbids all network access; `--frozen` combines `--locked` and `--offline`, making it the standard flag for air-gapped CI builds against a vendored tree.

## 4. Read-Only Semantics vs `[patch]` (`I246`)

- **Never edit files directly inside `vendor/`**: Cargo treats vendored sources as read-only (identical to registry and git caches) and does not track incremental modifications inside them reliably. To customize an upstream crate, declare a `[patch]` section or a `path` dependency pointing to a separate local checkout so Cargo handles incremental rebuilds properly.

## 5. Actionable Engineering Takeaways

1. **Commit `.cargo/config.toml` alongside `cargo vendor --locked --versioned-dirs`**: Ensures reproducible air-gapped builds (`cargo build --frozen`) with clean version-scoped diffs when upgrading dependencies.
2. **Use `[patch]` instead of mutating vendored directories in place**: Preserves Cargo's read-only cache assumptions and prevents silent stale-artifact bugs during incremental rebuilds.
3. **Pass `-s` for auxiliary tools or fuzzing manifests**: Keeps all workspace and auxiliary manifests synchronized inside one vendor tree.

## 6. References

- [The Cargo Book: `cargo vendor`](https://doc.rust-lang.org/cargo/commands/cargo-vendor.html)
- [Arch Linux Manual: `cargo-vendor(1)`](https://man.archlinux.org/man/cargo-vendor.1.en)
