# Cargo Targets: Auto-Discovery Controls, `required-features` Gating, and `default-run` Selection

- **Track / Cells**: Track I (`I355`-`I357`)
- **Batch**: `21513-b270`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

Every Cargo package defines one or more **targets** -- `[lib]`, `[[bin]]`, `[[example]]`, `[[test]]`, and `[[bench]]` -- corresponding to crates compiled from source files. While Cargo infers targets automatically from conventional directories (`src/lib.rs`, `src/main.rs`, `src/bin/`, `examples/`, `tests/`, `benches/`), multi-binary and feature-gated packages rely on explicit manifest controls (`required-features`, `default-run`, target boolean flags, and `auto*` discovery toggles) to keep builds, tests, and documentation predictable.

## Feature-Gating Targets with `required-features`

The `required-features` array declares which Cargo features must be enabled for a target to be compiled:

```toml
[features]
postgres = []
tools = []

[[bin]]
name = "my-pg-tool"
required-features = ["postgres", "tools"]
```

Key behavioral rules:

- **Applicable Targets**: `required-features` applies to `[[bin]]`, `[[bench]]`, `[[test]]`, and `[[example]]` targets. It has **no effect on `[lib]`**.
- **Default Skipping**: During `cargo build`, `cargo test`, `cargo doc`, and `cargo rustdoc`, any target whose `required-features` are not all enabled is silently skipped rather than failing compilation.
- **Explicit Selection Error**: Passing `--bin my-pg-tool` without enabling the required features causes Cargo to report an explicit error naming the missing features.

## Disambiguating Multi-Binary Packages with `default-run`

When a package defines more than one `[[bin]]` target, invoking `cargo run` without `--bin <name>` fails with an ambiguity error unless `[package] default-run = "<bin-name>"` is set in `Cargo.toml`. Setting `default-run` keeps `cargo run` ergonomic for primary CLI binaries while still allowing auxiliary utilities under `src/bin/`.

## Disabling Target Auto-Discovery and Per-Target Execution Flags

- **Manifest Auto-Discovery Toggles**: Setting `autolib = false`, `autobins = false`, `autoexamples = false`, `autotests = false`, or `autobenches = false` in `[package]` disables filesystem auto-discovery for that target class, ensuring only explicitly declared targets in `Cargo.toml` are built.
- **Per-Target Flags**:
  - `test = false`: Excludes a library or binary from `cargo test` unit test compilation by default.
  - `bench = false`: Excludes a target from `cargo bench` by default.
  - `doc = false`: Excludes a binary or library from `cargo doc` by default (overridden if the target is explicitly selected via `--bin` / `--lib`).
  - `crate-type`: Configurable only on `[lib]` and `[[example]]` (binaries, tests, and benchmarks are always `bin`).
- **Workspace Target Selection & `host-tuple`**: `cargo build` / `cargo test` support `--all-targets` (`--lib --bins --tests --benches --examples`) and `--target host-tuple` to resolve the host triple dynamically (useful for cross-platform `xtask` binaries).

## Primary Sources

- [The Cargo Book: Cargo Targets Reference](https://doc.rust-lang.org/cargo/reference/cargo-targets.html)
- [The Cargo Book: Manifest Format](https://doc.rust-lang.org/cargo/reference/manifest.html)
- [The Cargo Book: cargo run](https://doc.rust-lang.org/cargo/commands/cargo-run.html)
