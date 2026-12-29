# Cargo `cargo info`: MSRV-Aware Package Metadata Inspection

- **Track / Cells**: Track I (`I265`, `I266`, `I267`)
- **Batch**: `21513-b202` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Local and Registry Package Inspection

`cargo info [options] <spec>` fetches metadata from a crate's `Cargo.toml` and displays it in a human-readable summary directly in the terminal:

- **Package ID `spec` resolution**: Accepts Package ID specifications following `cargo-pkgid(1)` syntax. If `<spec>` matches a package in the current workspace, Cargo displays metadata from the local `Cargo.toml` (creating `Cargo.lock` if absent).
- **MSRV-aware version selection**: When no explicit version is supplied in `<spec>`, `cargo info` automatically selects an appropriate version compatible with the active toolchain's **Minimum Supported Rust Version (MSRV)** rather than blindly showing an incompatible latest release.
- **Registry targeting**: Supports `--registry <name>` (defaulting to `registry.default`, i.e., `crates-io`) and `--index <url>` for inspecting crates in private or alternate registries.

## 2. Determinism, Offline Mode, and Exit Codes

- **`--locked`**: Asserts that `Cargo.lock` exists and matches the exact dependency resolution without modification (ideal for deterministic CI inspection).
- **`--offline`**: Prevents any network access, restricting inspection to locally cached index entries and crates pre-fetched with `cargo fetch`.
- **`--frozen`**: Equivalent to passing both `--locked` and `--offline`.
- **Exit status**: Returns `0` on success and `101` when Cargo fails to complete the lookup or validation.

## 3. Primary Sources

- The Cargo Book -- `cargo info`: https://doc.rust-lang.org/cargo/commands/cargo-info.html
