# Cargo `cargo remove`: Manifest Dependency Pruning

- **Track / Cells**: Track I (`I256`, `I257`, `I258`)
- **Batch**: `21513-b196` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Command Scope and Section Selectors

`cargo remove [options] dependency...` removes one or more dependency entries from a `Cargo.toml` manifest file while keeping surrounding TOML formatting intact:

- **Default section**: Without section flags, removes from `[dependencies]` (e.g., `cargo remove regex`).
- **`--dev`**: Removes from `[dev-dependencies]` (e.g., `cargo remove --dev trybuild`).
- **`--build`**: Removes from `[build-dependencies]`.
- **`--target <target>`**: Removes from the target-specific dependency table (e.g., `cargo remove --target x86_64-pc-windows-gnu nom` or quoted `cfg(...)` expressions like `--target 'cfg(unix)'` to prevent shell expansion).

## 2. Workspace Targeting, Dry-Run, and Lockfile Flags

- **`-p` / `--package <spec>...`**: Selects the specific workspace member package whose `Cargo.toml` is modified.
- **`--manifest-path <path>`**: Targets an explicit `Cargo.toml` path instead of searching upward from the current working directory.
- **`--dry-run`**: Validates and previews the removal without writing changes to `Cargo.toml`.
- **`--locked`, `--offline`, `--frozen`**:
  - `--locked` asserts that `Cargo.lock` exists and matches resolved dependencies without requiring updates (failing in CI if lockfile drift would occur).
  - `--offline` prevents Cargo from accessing the network, restricting resolution to locally cached crates (typically pre-populated via `cargo fetch`).
  - `--frozen` combines `--locked` and `--offline`.

## 3. Primary Sources

- The Cargo Book -- `cargo remove`: https://doc.rust-lang.org/cargo/commands/cargo-remove.html
