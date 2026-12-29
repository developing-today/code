# Cargo `cargo run`: Target Selection, Argument Forwarding, and Working Directory Semantics

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b216` / Track I (`I283`-`I285`)
- **Primary References**:
  - The Cargo Book: `cargo run` (`https://doc.rust-lang.org/cargo/commands/cargo-run.html`).
  - The Cargo Book: _The Manifest Format_ (`https://doc.rust-lang.org/cargo/reference/manifest.html`).

## 1. Execution Model and Working Directory

`cargo run` compiles and executes a binary or example target of a local package:

- **Argument Splitting (`--`)**: Options appearing **before** `--` are interpreted by Cargo; all arguments following `--` are passed verbatim to the executed binary (e.g., `cargo run --example exname -- --exoption exarg1 exarg2`).
- **Working Directory Preservation**: Unlike `cargo test` and `cargo bench` (which execute with the package root as working directory), `cargo run` sets the executed binary's working directory to the **caller's current working directory**, matching direct shell invocation.

## 2. Package, Target, and Feature Selection

1. **Package Selection (`-p, --package <spec>`)**: Defaults to the package in the current working directory; `-p` selects a specific workspace member.
2. **Target Selection (`--bin`, `--example`, `default-run`)**:
   - With no target flags, `cargo run` runs the package's sole binary target.
   - If a package defines multiple binary targets, Cargo errors unless `--bin <name>` is passed or `[package] default-run = "<name>"` is declared in `Cargo.toml`.
   - `--example <name>` compiles and runs an example target under `examples/`.
3. **Profile and Build Controls**: Defaults to the `dev` profile; `-r` / `--release` selects the optimized release profile (or `--profile <name>` for custom profiles). Supports `-F`/`--features`, `--locked`, `--offline`, `-j`/`--jobs`, `--keep-going`, and `--target <triple>` (including `"host-tuple"`).

## 3. Spec-Gen and Verification Implications

- Developer workflow and CLI harness specs invoking `cargo run` should explicitly separate Cargo flags from binary arguments with `--`, set `default-run` in multi-binary packages (or always pass `--bin`), and account for `cargo run` inheriting the caller's current working directory rather than the package root.
  - The Cargo Book: _The Manifest Format_ (`https://doc.rust-lang.org/cargo/reference/manifest.html`).
