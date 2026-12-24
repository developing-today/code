# Research Supplement: Cargo `cargo new` and `cargo init`

- **Batch**: `21513-b218` (`offset-producer-seat`)
- **Track / Tasks**: Track I (`I286`, `I287`, `I288`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Cargo Book, `cargo init`: https://doc.rust-lang.org/cargo/commands/cargo-init.html
  - The Cargo Book, _Cargo Commands_: https://doc.rust-lang.org/cargo/commands/

## 1. Directory Creation vs. In-Place Initialization (I286)

`cargo new` and `cargo init` share the same scaffolding model with one primary distinction in target directory lifecycle:

- **`cargo new [options] <path>`**: Creates a brand-new directory at `<path>` and populates a fresh Cargo package inside it.
- **`cargo init [options] [path]`**: Creates a Cargo manifest (`Cargo.toml`) inside an existing directory (defaulting to the current working directory if `[path]` is omitted). If conventionally named Rust source files already exist in the directory, `cargo init` preserves and uses them rather than overwriting them; otherwise, it generates a sample `src/main.rs` (for `--bin`) or `src/lib.rs` (for `--lib`).

### Package Naming and Target Selection

- **`--bin`** (default): Scaffolds a binary crate with `src/main.rs`.
- **`--lib`**: Scaffolds a library crate with `src/lib.rs`.
- **`--name <name>`**: Overrides the package name in `Cargo.toml` (defaults to the directory name).

## 2. Rust Edition, VCS Initialization, and Registry Controls (I287)

| Flag                    | Default / Behavior                                                                                                                                                            | Allowed Values                            |
| :---------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------- |
| `--edition <edition>`   | Sets `package.edition` in `Cargo.toml` (default `2024` on current toolchains).                                                                                                | `2015`, `2018`, `2021`, `2024`            |
| `--vcs <vcs>`           | Initializes a new VCS repository (default `git`, or `cargo-new.vcs` config value, or `none` if already inside an existing VCS repository).                                    | `git`, `hg`, `pijul`, `fossil`, `none`    |
| `--registry <registry>` | Sets `package.publish` in `Cargo.toml` to restrict publishing to the named registry; falls back to `registry.default` config if configured, otherwise leaves `publish` unset. | Any registry name defined in Cargo config |

## 3. Configuration Overrides, Common Flags, and Exit Status (I288)

Both commands honor standard Cargo invocation and configuration controls:

- **`--config KEY=VALUE` or `--config PATH`**: Overrides Cargo config values (such as `cargo-new.vcs` or `registry.default`) from the CLI in TOML syntax; repeatable.
- **`+<toolchain>`**: When installed via `rustup`, a leading `+stable` or `+nightly` argument selects the toolchain before Cargo parses subcommand flags.
- **`-C <PATH>`** (nightly-only, requires `-Z unstable-options`): Changes the working directory prior to manifest discovery and scaffolding; must appear before the subcommand name.
- **Display flags**: `-v`/`--verbose` (repeatable; `term.verbose`), `-q`/`--quiet` (`term.quiet`), and `--color auto|always|never` (`term.color`).
- **Exit codes**: `0` on success; `101` if Cargo fails to complete.

## 4. Implementation Checklist for Spec-Gen Tooling

- Pass `--vcs none` explicitly in automated code generators and test fixtures so nested repositories or `.gitignore` files are never created unexpectedly.
- Pin `--edition` explicitly in generated scaffolding commands to keep builds deterministic across toolchain upgrades.
- Use `cargo init` when wrapping pre-existing `.rs` sources into a Cargo package so existing entrypoints are preserved.
