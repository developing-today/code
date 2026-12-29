# Research Supplement: Cargo Feature Resolver v2 and v3 (I310-I312)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track I (`I310`-`I312`)
- **Batch / Seat**: `21513-b236` (`offset-producer-seat`)
- **Primary Source**:
  - The Cargo Book -- Dependency Resolution: https://doc.rust-lang.org/cargo/reference/resolver.html

## 1. Workspace-Level Resolver Scope

Cargo's `resolver` setting (`"1"`, `"2"`, or `"3"`) is a global workspace-level option configured in the root `[package]` manifest or in `[workspace]` for virtual workspaces. Resolver declarations in transitive dependencies are ignored; only the top-level workspace controls how features and versions are unified across the dependency graph, and resolved versions are recorded in `Cargo.lock`.

- `resolver = "1"`: Legacy default for Rust 2015 and 2018 editions (and virtual workspaces without an explicit `resolver` key).
- `resolver = "2"`: Default when `package.edition = "2021"`.
- `resolver = "3"`: Default when `package.edition = "2024"` (requires Rust `1.84+`).

## 2. Feature Isolation in Resolver v2

Under `resolver = "1"`, Cargo merges features across all dependency kinds and target platforms for any shared crate, causing subtle compilation failures (most notably leaking `std` into `no_std` targets). `resolver = "2"` eliminates three specific unification hazards:

1. **Target-specific dependencies**: Features enabled on `[target.'cfg(...)'.dependencies]` are not activated unless Cargo is actually building for a matching target.
2. **Build dependencies and proc-macros**: Features enabled on `[build-dependencies]` or procedural macros are not unified with normal `[dependencies]` of target crates (for example, a build script enabling `std` on `log` will not force `std` onto a `no_std` library target).
3. **Dev-dependencies**: Features enabled on `[dev-dependencies]` are not unified with normal `[dependencies]` unless Cargo is building dev targets such as `cargo test` or `--all-targets`.

## 3. MSRV-Aware Resolution in Resolver v3

`resolver = "3"` builds on v2's feature isolation and changes the default of `resolver.incompatible-rust-versions` from `"allow"` to `"fallback"`. When `"fallback"` is active:

- Cargo compares candidate dependency versions' `package.rust-version` (MSRV) against the workspace's configured `rust-version` (or active `rustc` version).
- Versions compatible with the MSRV are preferred over newer SemVer-compatible releases that require a higher compiler version.
- If no compatible version exists, Cargo falls back to selecting an incompatible version rather than failing immediately during resolution, allowing `rustc` or CI checks to surface the MSRV mismatch clearly.

## 4. Inspection and Spec-Gen Design Implications

- **Graph auditing**: Use `cargo tree` (and `cargo tree -e features`) to verify whether target, build, or dev features remain isolated and which crate activates a given feature.
- **Virtual workspace pitfall**: Because virtual workspaces have no `[package]` table and therefore no package `edition`, specs for multi-crate Rust repositories must explicitly declare `resolver = "2"` or `resolver = "3"` inside `[workspace]` to avoid silently falling back to `"1"`.
- **Lockfile reproducibility**: Updating `resolver` from `"2"` to `"3"` can alter selected crate versions in `Cargo.lock` for MSRV-pinned repositories; plan lockfile regeneration and CI matrix verification together.
