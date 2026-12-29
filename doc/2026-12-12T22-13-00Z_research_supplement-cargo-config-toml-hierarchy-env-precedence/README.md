# Track I Supplement (I103-I105): Cargo .cargo/config.toml Hierarchical Discovery & Environment Variable Precedence

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Build Systems, Packaging & Toolchains) -- `I103`, `I104`, `I105`
- **Created**: 2026-12-12T22:13:00Z

## 1. Scope & Motivation

Cargo separates project metadata (`Cargo.toml`) from environment- and
machine-specific build settings (`.cargo/config.toml`). Misunderstanding how
Cargo walks parent directories, merges TOML tables, and resolves `CARGO_*`
environment variable overrides frequently causes surprise linker flags,
cross-compilation runner mismatches, or CI/local build divergence.

## 2. Hierarchical Directory Discovery (`I103`)

When Cargo runs inside a directory such as `/projects/foo/bar/baz`, it probes
for `.cargo/config.toml` (and legacy `.cargo/config`) in the **current working
directory** and walks upward through every parent directory up to the
filesystem root, followed by `$CARGO_HOME/config.toml`:

| Priority        | Source                                    | Behavior                                                                                                                  |
| --------------- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| **1 (Highest)** | Command-line `--config` flags             | Overrides both environment variables and TOML files                                                                       |
| **2**           | `CARGO_*` environment variables           | Takes precedence over all TOML configuration files                                                                        |
| **3**           | Nearest `.cargo/config.toml` (CWD upward) | Closer directory configs override ancestor configs; arrays are typically merged/appended while scalar keys are overridden |
| **4 (Lowest)**  | `$CARGO_HOME/config.toml`                 | Machine-wide user defaults                                                                                                |

## 3. Environment Variable Naming Rules (`I104`)

Every configuration key `foo.bar` maps deterministically to an environment
variable `CARGO_FOO_BAR`:

- **Normalization Rule**: Prefix with `CARGO_`, convert ASCII letters to
  **UPPERCASE**, and replace every dot (`.`) and hyphen (`-`) with an
  underscore (`_`).
- **Concrete Example**: The TOML key
  `target.x86_64-unknown-linux-gnu.runner` is overridden by setting:
  `CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER`
- **Precedence**: Environment variables always win over `.cargo/config.toml`
  files, making them the clean mechanism for CI jobs to inject custom runners,
  linkers, or target-specific `rustflags` without mutating checked-in files.

## 4. Operational Pitfalls (`I105`)

- **Invocation CWD Matters**: Because Cargo begins its config walk from the
  _current working directory_ (not necessarily the manifest path passed via
  `--manifest-path`), running `cargo --manifest-path repo/Cargo.toml` from a
  parent directory can miss `repo/.cargo/config.toml`.
- **Keep Checked-In Config Portable**: Commit only workspace-universal
  settings (such as `[alias]` or shared target runners guarded by target
  triple) to repo `.cargo/config.toml`, and keep machine-specific paths or
  tokens in `$CARGO_HOME/config.toml` or CI environment variables.

## 5. Primary References

- The Cargo Book -- Configuration (Hierarchical structure & Environment variables):
  https://doc.rust-lang.org/cargo/reference/config.html
