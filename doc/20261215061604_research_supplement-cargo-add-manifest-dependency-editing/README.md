# Cargo `cargo add`: Programmatic `Cargo.toml` Dependency Editing

- **Track / Cells**: Track I (`I253`, `I254`, `I255`)
- **Batch**: `21513-b193` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Source Selection and Manifest Updates

`cargo add` adds new dependencies or modifies existing entries directly in `Cargo.toml` while preserving formatting and printing a summary of enabled (`+`) and disabled (`-`) crate features.

- **Explicit sources**:
  - Registry version constraint: `cargo add nom@5` (optionally `--registry <name>` for alternate registries).
  - Local path: `cargo add --path ../my-crate`.
  - Git repository: `cargo add --git <url>` with optional `--branch`, `--tag`, or `--rev <sha>`.
- **Automatic fallback order**: When no source is explicitly specified, Cargo checks existing dependencies in other tables (such as `dev-dependencies`), workspace members, and finally the latest compatible release in the default registry (`crates-io`).
- **Idempotent updates**: Running `cargo add` on a crate already present in the target table updates that entry in place with the newly supplied flags.

## 2. Section Targeting and Feature Controls

- **Dependency tables**:
  - Default adds to `[dependencies]`; `--dev` targets `[dev-dependencies]`; `--build` targets `[build-dependencies]`.
  - `--target 'cfg(unix)'` (or a specific target triple) writes to `[target.'cfg(unix)'.dependencies]` (quote `cfg(...)` expressions to prevent shell expansion).
- **Feature and optionality flags**:
  - `-F` / `--features` activates one or more features (supporting `package-name/feature-name` syntax when adding multiple crates, e.g., `cargo add serde serde_json -F serde/derive`).
  - `--no-default-features` / `--default-features` toggle default feature activation.
  - `--optional` / `--no-optional` toggle optional dependency status.
  - `--rename <alias>` binds the crate under a different Rust identifier in `Cargo.toml` (remembering that downstream feature syntax references the renamed alias, not the upstream package name).

## 3. Dry Runs, Workspaces, and Offline Use

- **`--dry-run`**: Resolves versions and prints the resulting feature set without writing `Cargo.toml`.
- **Workspace targeting**: Use `-p <pkg>` / `--package <pkg>` to edit a specific workspace member manifest.
- **Offline and locked modes**: Supports `--offline` (restricting resolution to locally cached crates), `--locked`, `--frozen`, and `--ignore-rust-version` when MSRV checks must be bypassed.

## 4. Primary Sources

- The Cargo Book (`cargo add` Reference): https://doc.rust-lang.org/cargo/commands/cargo-add.html
- The Cargo Book (`Specifying Dependencies`): https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html
