# Research Supplement: Cargo Workspace Inheritance

- **Batch**: `21513-b232` | **Track**: `I` (`I304`-`I306`)
- **Primary Sources**:
  - [The Cargo Book: Workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html)
  - [The Cargo Book: Lints](https://doc.rust-lang.org/cargo/reference/lints.html)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. I304 -- Workspace Manifest Model and Explicit Opt-In

A Cargo workspace manages multiple member crates sharing a single root `Cargo.lock` and default `target/` directory. Unlike `[profile.*]`, `[patch]`, and `[replace]` -- which are recognized only in the workspace root manifest and apply implicitly -- workspace inheritance tables (`[workspace.package]`, `[workspace.dependencies]`, and `[workspace.lints]`) require **explicit opt-in** in each member crate's `Cargo.toml`.

- **`[workspace.package]`**: Centralizes shared package metadata (`version`, `edition`, `authors`, `license`, `repository`, `rust-version`, etc.). Member crates inherit individual keys with `{key}.workspace = true` (e.g., `edition.workspace = true`).
- **`[workspace.dependencies]`**: Centralizes version constraints, path/git sources, and baseline features for shared crates. Member crates inherit via `dep = { workspace = true }` (or `dep.workspace = true`).
- **`[workspace.lints]`**: Centralizes `rust`, `clippy`, and `cargo` lint levels and priorities. Member crates MUST opt in explicitly with `[lints] workspace = true`; omitting `[lints]` does NOT inherit workspace lints.

## 2. I305 -- Feature Merging, Optionality, and Cargo Lints

- **Additive Feature Semantics**: Features declared in `[workspace.dependencies]` are **additive** with features specified in a member's `[dependencies]` table (`dep = { workspace = true, features = ["extra"] }`). Setting `default-features = false` at the workspace level lets members opt into defaults selectively, whereas setting `default-features = true` (the default) at the workspace level cannot be undone by a member setting `default-features = false`.
- **Optionality Constraint**: Dependencies declared in `[workspace.dependencies]` CANNOT be marked `optional = true`; optionality is strictly a per-member decision (`dep = { workspace = true, optional = true }`).
- **Built-In Workspace Hygiene Lints**: Cargo provides warn-by-default lints (`[lints.cargo]`) specifically for inheritance drift:
  - `missing_lints_inheritance`: Warns when `[workspace.lints]` is defined in the root manifest but a member omits `[lints]` (distinguished from intentional non-inheritance via an empty `[lints]` table).
  - `unused_workspace_dependencies` and `unused_workspace_package_fields`: Flag root entries no member inherits.

## 3. I306 -- Publishing Resolution and Spec-Gen Invariants

- **Manifest Expansion on `cargo publish`**: When publishing a member crate, Cargo rewrites inherited `workspace = true` fields into concrete version/metadata values in the packaged `Cargo.toml` so downstream consumers outside the workspace can resolve the crate standalone.
- **Root vs. Virtual Workspaces**: In a virtual workspace (no `[package]` in root `Cargo.toml`), commands operate on all `members` (or `default-members`) by default; when a root package exists, bare commands target only the root package unless `--workspace` or `-p` is passed.
- **Spec-Gen Invariants**: Any Cargo workspace validator or manifest generator MUST enforce: (1) zero `optional = true` keys inside `[workspace.dependencies]`, (2) explicit `[lints] workspace = true` (or explicit empty `[lints]`) across all members whenever `[workspace.lints]` exists, and (3) `default-features = false` in `[workspace.dependencies]` whenever any member needs minimal feature sets.
