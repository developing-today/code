# Cargo `cargo uninstall`: Binary Removal, Root Precedence, and Metadata Tracking

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b214` / Track I (`I280`-`I282`)
- **Primary References**:
  - The Cargo Book: `cargo uninstall` (`https://doc.rust-lang.org/cargo/commands/cargo-uninstall.html`).
  - The Cargo Book: `cargo install` (`https://doc.rust-lang.org/cargo/commands/cargo-install.html`).
  - The Cargo Book: _Configuration_ (`https://doc.rust-lang.org/cargo/reference/config.html`).

## 1. Command Scope and Selection Options

`cargo uninstall` removes Rust binary packages previously installed via `cargo install`. Packages are identified by a package ID specification (`spec`, as defined by `cargo-pkgid(1)`):

- **`-p, --package <spec>...`**: Target one or more installed packages to remove.
- **`--bin <name>...`** (and `--example`): By default, `cargo uninstall` removes **all** binaries belonging to the target crate. Passing `--bin` restricts removal to only the named executable(s) while leaving other binaries from the same package intact.
- **`--root <dir>`**: Explicitly targets the installation root directory containing the `bin/` folder and Cargo's installation metadata.

## 2. Installation Root Resolution Precedence

Both `cargo install` and `cargo uninstall` resolve the active installation root in strict precedence order (highest first):

1. `--root <dir>` CLI flag.
2. `CARGO_INSTALL_ROOT` environment variable.
3. `install.root` Cargo configuration value.
4. `CARGO_HOME` environment variable.
5. `$HOME/.cargo` (or `%USERPROFILE%\.cargo` on Windows).

## 3. Tracking Metadata and `--no-track` Interactions

- By default, `cargo install` maintains an installation tracking metadata file in the installation root directory so `cargo install --list` and `cargo uninstall` know which binaries belong to which package and protect against concurrent installation races.
- Binaries installed with `cargo install --no-track` are **not** recorded in the tracking metadata file; consequently, `cargo uninstall` cannot automatically discover or remove them, and re-installing over them requires `--force`.
- Common Cargo flags (`+toolchain`, `--config KEY=VALUE`, `-q`/`-v`) apply normally, and configuration discovery for user-level install/uninstall operations begins at `$CARGO_HOME/config.toml` rather than project-local `.cargo/config.toml`.

## 4. Spec-Gen and Verification Implications

- CLI lifecycle specs for Rust toolchains should explicitly assert the 5-level installation root precedence chain and handle `--no-track` untracked binaries cleanly rather than assuming every executable under `$CARGO_HOME/bin` is registered for `cargo uninstall`.
  - The Cargo Book: *Configuration* (`https://doc.rust-lang.org/cargo/reference/config.html`).
