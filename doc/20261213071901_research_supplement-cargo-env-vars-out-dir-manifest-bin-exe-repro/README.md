# Research Supplement: Cargo Environment Variables (`OUT_DIR`, `CARGO_MANIFEST_PATH`, `CARGO_BIN_EXE_<name>`) & Build Reproducibility

- **Batch**: `21513-b99` (`code-producer-seat`)
- **Track / Cells**: Track I (`I127`-`I129`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Cargo's build-time vs runtime environment variable contract and reproducibility pitfalls from [The Cargo Book Changelog](https://doc.rust-lang.org/beta/cargo/CHANGELOG.html), [rust-lang/cargo#8593 (Compile-time vs Runtime Env Vars)](https://github.com/rust-lang/cargo/issues/8593), and [Yocto Project Bug 16094 (Cargo Test Package Reproducibility)](https://bugzilla.yoctoproject.org/show_bug.cgi?id=16094).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Compile-Time-Only vs Runtime-Present Variables

Cargo injects a suite of `CARGO_*` variables when compiling crates and running tests, but **not all of them exist at test runtime**:

- **Present at Compile Time & `cargo test` Runtime**: `CARGO_MANIFEST_DIR`, `CARGO_MANIFEST_PATH` (pointing directly to `Cargo.toml`, added in cargo#14404), `CARGO_HOME`, and package metadata (`CARGO_PKG_NAME`, `CARGO_PKG_VERSION`, `CARGO_PKG_AUTHORS`, etc.).
- **Build-Time Only (`env!()`, NOT guaranteed via `std::env::var` at runtime)**:
  - **`CARGO_BIN_EXE_<name>`**: Absolute path to a binary target's compiled executable, set **only while compiling** integration tests/benchmarks. Reading it with `std::env::var("CARGO_BIN_EXE_foo")` inside a test fails unless captured at compile time via `env!("CARGO_BIN_EXE_foo")` (or injected explicitly by a test runner).
  - **`OUT_DIR`**: Absolute path to the build script output directory, set during compilation (used with `include!(concat!(env!("OUT_DIR"), "/..."))`), not present when executing the resulting binary directly.

### 2.2 Reproducibility Hazard of Embedding Absolute Paths via `env!()`

Embedding `env!("CARGO_BIN_EXE_<name>")`, `env!("CARGO_MANIFEST_DIR")`, or `env!("OUT_DIR")` directly into compiled binaries bakes **host-specific absolute filesystem paths** into the binary artifact:

- Packaged test suites (e.g., Yocto/Nix/cross-compiled ptest bundles) become non-reproducible across build directories and break when relocated to a target host.
- A portable pattern is gating runtime lookup behind a feature flag (or checking `std::env::var_os("CARGO_BIN_EXE_<name>")` first before falling back to `option_env!("CARGO_BIN_EXE_<name>")`) so relocated test runners can override the executable path cleanly.

## 3. Architecture & Operational Guardrails

| Hazard                                             | Root Cause                                                                                      | Guardrail                                                                                                   |
| -------------------------------------------------- | ----------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| Integration test fails with `VarError::NotPresent` | Calling `std::env::var("CARGO_BIN_EXE_...")` at runtime when Cargo only sets it at compile time | Use `std::env::var_os(...).or_else(                                                                         |     | option_env!(...).map(Into::into))`so both`cargo test` and external runners work |
| Non-reproducible binaries leaking build-host paths | Baking `env!("CARGO_MANIFEST_DIR")` or `env!("OUT_DIR")` strings into production code           | Restrict `OUT_DIR` to `include!`/`include_bytes!` and never bake host manifest paths into release artifacts |
| Fragile `Cargo.toml` path joins                    | Manually appending `/Cargo.toml` to `CARGO_MANIFEST_DIR`                                        | Use `CARGO_MANIFEST_PATH` where supported (modern Cargo) or `Path::join`                                    |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Changelog -- The Cargo Book](https://doc.rust-lang.org/beta/cargo/CHANGELOG.html)
- [rust-lang/cargo#8593: Compile-Time vs Runtime Environment Variables](https://github.com/rust-lang/cargo/issues/8593)
- [Yocto Project Bug 16094: Cargo-Based Test Package Reproducibility](https://bugzilla.yoctoproject.org/show_bug.cgi?id=16094)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Integration test fails with `VarError::NotPresent` | Calling `std::env::var("CARGO_BIN_EXE_...")` at runtime when Cargo only sets it at compile time | Use `std::env::var_os(...).or_else(|| option_env!(...).map(Into::into))` so both `cargo test` and external runners work |
  | Non-reproducible binaries leaking build-host paths | Baking `env!("CARGO_MANIFEST_DIR")` or `env!("OUT_DIR")` strings into production code | Restrict `OUT_DIR` to `include!`/`include_bytes!` and never bake host manifest paths into release artifacts |
  | Fragile `Cargo.toml` path joins | Manually appending `/Cargo.toml` to `CARGO_MANIFEST_DIR` | Use `CARGO_MANIFEST_PATH` where supported (modern Cargo) or `Path::join` |
