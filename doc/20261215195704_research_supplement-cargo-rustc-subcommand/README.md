# Research Supplement: Cargo `cargo rustc` Subcommand

- **Batch**: `21513-b220` (`offset-producer-seat`)
- **Track / Tasks**: Track I (`I289`, `I290`, `I291`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Cargo Book, `cargo rustc`: https://doc.rust-lang.org/cargo/commands/cargo-rustc.html
  - The Cargo Book, _Environment Variables_ (`RUSTFLAGS`): https://doc.rust-lang.org/cargo/reference/environment-variables.html
  - The Cargo Book, _Configuration_ (`build.rustflags`): https://doc.rust-lang.org/cargo/reference/config.html

## 1. Final-Crate Forwarding vs. `RUSTFLAGS` (I289)

`cargo rustc [options] [-- args]` compiles the selected target of the current package (or `-p <pkg>`) along with all of its dependencies, passing any trailing `[-- args]` **exclusively to the final `rustc` invocation** for that target:

| Mechanism                               | Scope of `rustc` Flags                                                                                                              | Cache Invalidation Impact                                      |
| :-------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------- |
| `cargo rustc -- <args>`                 | Applied **only** to the final target crate invocation; Cargo still passes required flags like `-L`, `--extern`, and `--crate-type`. | Dependencies are not recompiled when trailing `<args>` change. |
| `RUSTFLAGS` env var / `build.rustflags` | Applied to **all** compiler invocations spawned by Cargo (including dependencies).                                                  | Changing flags rebuilds the entire dependency graph.           |

## 2. Single-Target Requirement and `--crate-type` Overrides (I290)

- **Single-target rule**: When trailing `-- <args>` are provided, `cargo rustc` requires that **only one target** be selected. If a package defines multiple targets (for example, both a library and binaries), callers must explicitly filter with `--lib`, `--bin <name>`, `--example <name>`, `--test <name>`, or `--bench <name>`.
- **`--crate-type` override**: `cargo rustc` supports overriding the `crate-type` field from `Cargo.toml` directly on the CLI without editing the manifest -- for example:

```bash
cargo rustc --lib --crate-type lib,cdylib
```

## 3. Cross-Compilation Targets, Profiles, and Determinism (I291)

- **`--target <tuple>`**: Compiles for a specific target triple (or the special value `host-tuple`, substituted with the host target triple, or a path to a custom target JSON specification). Setting `--target` places build outputs in a target-scoped subdirectory under `target/`.
- **Profiles and offline flags**: Supports `-r`/`--release`, `--profile <name>`, `--offline`, and `--config KEY=VALUE` overrides, plus `rustup` `+<toolchain>` selection and nightly `-C <PATH>` (`-Z unstable-options`).

## 4. Implementation Checklist for Spec-Gen Tooling

- Use `cargo rustc --lib -- <flags>` (not `RUSTFLAGS`) for single-crate inspection tasks (`--emit=asm`, `--emit=mir`, `-Z macro-backtrace`, lint probes) so dependency caches stay warm.
- Always include an explicit target selector (`--lib` or `--bin <name>`) in scripted `cargo rustc -- ...` commands so adding a second binary target never breaks the script.
- Use `cargo rustc --lib --crate-type ...` in CI packaging pipelines when producing `cdylib`/`staticlib` artifacts without polluting `Cargo.toml` for normal Rust consumers.
