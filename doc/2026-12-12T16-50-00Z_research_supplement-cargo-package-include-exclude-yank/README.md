# Track I Supplement (I88-I90): Cargo Package Include/Exclude Rules, .crate Normalization & Yank Semantics

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Rust & Cargo Build/Packaging Tooling) -- `I88`, `I89`, `I90`
- **Created**: 2026-12-12T16:50:00Z

## 1. Scope & Motivation

Publishing Rust crates to `crates.io` or private registries relies on
`cargo package` to assemble a compressed `.crate` tarball and verify that it
compiles standalone. Misunderstanding `include` vs `exclude` precedence,
manifest normalization, or `cargo yank` immutability frequently causes bloated
tarballs, broken downstream builds, or accidental exposure of unignored local
files.

## 2. `include` vs `exclude` Precedence & `.gitignore` Rules (`I88`)

| Manifest Setting                    | Behavior During `cargo package`                                                                                           | Common Pitfall                                                                                                         |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| **Neither `include` nor `exclude`** | Includes all files in the package root except gitignored files (in a git repo) or dot-prefixed hidden files (outside git) | Assuming untracked temporary artifacts are excluded when `.gitignore` is incomplete                                    |
| **`exclude = [...]`**               | Excludes matching gitignore-style patterns in addition to VCS ignore rules                                                | Forgetting that `Cargo.toml`, minimized `Cargo.lock`, and `license-file` are always included                           |
| **`include = [...]`**               | Mutually exclusive with `exclude` -- **overrides `exclude` and disables `.gitignore` filtering**                          | Setting `include` without negation patterns (`!/examples/big_example`), unintentionally shipping ignored build outputs |
| **Always Excluded**                 | Sub-packages (subdirectories containing their own `Cargo.toml`) and a root `target/` directory                            | Expecting nested workspace members to be bundled inside a parent `.crate` tarball                                      |

- Always inspect the exact packaged file list before release using
  `cargo package --list`.
- Note the build-script interaction: when a package has a `build.rs` that emits
  no `rerun-if-*` directives, Cargo uses the `include`/`exclude` file list to
  decide when to rerun the build script.

## 3. `.crate` Tarball Normalization & `.cargo_vcs_info.json` (`I89`)

When `cargo package` creates the `.crate` archive in `target/package/`:

- **Manifest Rewriting**: Cargo rewrites and normalizes `Cargo.toml`, stripping
  `[patch]`, `[replace]`, and `[workspace]` sections so the published crate is
  self-contained.
- **Path Dependency Rules**: Regular and build `path` dependencies are rejected
  unless they also specify a `version` key; Cargo strips the `path` key in the
  published manifest (whereas `dev-dependencies` do not carry this restriction).
- **VCS Metadata & Lockfile**: Cargo embeds `.cargo_vcs_info.json` recording
  the current VCS commit hash and whether the worktree was dirty, flattens
  symlinks to their target files, and includes a minimized `Cargo.lock` unless
  `--exclude-lockfile` is passed.
- **Publish Guardrails**: Set `publish = false` (or omit `version`) in
  `[package]` to prevent accidental publication of internal crates, or specify
  `publish = ["my-registry"]` to restrict uploads to an explicit registry list.

## 4. `cargo yank` & Registry Immutability Semantics (`I90`)

- **Non-Destructive Removal**: Running `cargo yank --version 1.0.1` (reversible
  with `--undo`) marks a version as yanked in the registry index but **never
  deletes** the `.crate` archive or its source code.
- **Existing vs New `Cargo.lock` Resolution**: Existing projects that already
  pin the yanked version in `Cargo.lock` continue to build without breaking,
  while any newly generated `Cargo.lock` (or `cargo update`) refuses to select
  the yanked version.
- **Incident Response Implication**: Because yanking does not erase published
  bytes from `crates.io` mirrors or caches, yanking cannot remediate
  accidentally published private keys or tokens -- rotate compromised values
  immediately.

## 5. Primary References

- The Cargo Book -- `cargo package`:
  https://doc.rust-lang.org/cargo/commands/cargo-package.html
- The Cargo Book -- The Manifest Format (`exclude`, `include`, `publish`):
  https://doc.rust-lang.org/cargo/reference/manifest.html
- The Cargo Book -- Publishing on crates.io (`cargo yank`):
  https://doc.rust-lang.org/cargo/reference/publishing.html
  | Manifest Setting | Behavior During `cargo package` | Common Pitfall |
  | --- | --- | --- |
  | **Neither `include` nor `exclude`** | Includes all files in the package root except gitignored files (in a git repo) or dot-prefixed hidden files (outside git) | Assuming untracked temporary artifacts are excluded when `.gitignore` is incomplete |
  | **`exclude = [...]`** | Excludes matching gitignore-style patterns in addition to VCS ignore rules | Forgetting that `Cargo.toml`, minimized `Cargo.lock`, and `license-file` are always included |
  | **`include = [...]`** | Mutually exclusive with `exclude` -- **overrides `exclude` and disables `.gitignore` filtering** | Setting `include` without negation patterns (`!/examples/big_example`), unintentionally shipping ignored build outputs |
  | **Always Excluded** | Sub-packages (subdirectories containing their own `Cargo.toml`) and a root `target/` directory | Expecting nested workspace members to be bundled inside a parent `.crate` tarball |
