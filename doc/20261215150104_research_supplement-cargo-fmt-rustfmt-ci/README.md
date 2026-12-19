# Cargo `cargo fmt` and `rustfmt`: Workspace Formatting, Edition/Style-Edition Parity, and CI `--check` Gates

- **Batch**: `21513-b211` (Track I, items `I277`-`I279`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [Rustfmt Repository -- `rust-lang/rustfmt`](https://github.com/rust-lang/rustfmt)
  - [Rustfmt Configuration Reference](https://rust-lang.github.io/rustfmt/)

## 1. Core `cargo fmt` Commands and CI Gating (`I277`)

`cargo fmt` invokes `rustfmt` across all binary, library, test, and example targets in a package or Cargo workspace:

- `cargo fmt --all`: Formats every member package in a workspace in place.
- `cargo fmt --all --check`: Exits non-zero and prints diffs without modifying files -- the standard non-mutating CI formatting gate.
- `cargo fmt -p <package>` / `--manifest-path <path>`: Scopes formatting to a single workspace member or external manifest.
- `RUSTFMT` environment variable (since `rustfmt` v1.4.22): Overrides which `rustfmt` binary `cargo fmt` executes.
- Output modes via `-- --emit`: `files` (overwrite, stable), `stdout` (stable), and nightly-only modes `coverage`, `checkstyle`, and `json`.

## 2. `edition` and `style_edition` Parity (`I278`)

A frequent source of editor-vs-CI formatting drift is invoking `rustfmt` directly versus via `cargo fmt`:

- `cargo fmt` automatically reads `edition` from `Cargo.toml`, whereas direct `rustfmt` invocations default to `edition = "2015"` unless `--edition` or `rustfmt.toml` specifies otherwise.
- `style_edition` is inferred from `edition` when omitted, so pinning **both** `edition` and `style_edition` in `rustfmt.toml` (for example, `edition = "2024"` and `style_edition = "2024"`) guarantees identical formatting across `cargo fmt`, standalone `rustfmt`, and IDE save hooks.

## 3. Configuration Discovery and Local Exclusions (`I279`)

- **Precedence**: `rustfmt` searches the target file's directory and parent directories for `rustfmt.toml` or `.rustfmt.toml`, falling back to the user home directory and global config directory (e.g., `.config/rustfmt/`). Unstable options require a nightly toolchain plus `unstable_features = true` (or `--unstable-features`).
- **Targeted skips**: Use `#[rustfmt::skip]` on individual items/expressions, or `#[rustfmt::skip::macros(name)]` / `#[rustfmt::skip::attributes(name)]` to exempt specific macros or attributes without disabling formatting file-wide.

## 4. CI Integration Checklist

- Commit a root `rustfmt.toml` pinning `edition` and `style_edition` so editor invocations match `cargo fmt --all --check`.
- Generate a baseline reference config via `rustfmt --print-config default rustfmt.toml` when auditing non-default overrides.
