# Research Supplement: Cargo Targets, `crate-type` Matrix & Auto-Discovery (`Cargo.toml`)

- **Batch**: `21513-b101` (`code-producer-seat`)
- **Track / Cells**: Track I (`I130`-`I132`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Cargo target definitions, library `crate-type` outputs, `required-features` gating, and automatic target discovery rules from [The Cargo Book: Cargo Targets](https://doc.rust-lang.org/cargo/reference/cargo-targets.html) and [Rust Release Notes (`cdylib` / `cargo rustc --crate-type`)](https://doc.rust-lang.org/releases.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Library `crate-type` Selection & FFI Artifacts

A package has at most one `[lib]` target (default `crate-type = ["lib"]`). Key crate types include:

- **`lib` / `rlib`**: Standard Rust library formats linked into downstream Rust crates (`rlib` is the static Rust intermediate format).
- **`cdylib`**: C-compatible dynamic library (`.so`, `.dylib`, `.dll`) designed for loading by non-Rust hosts (Python, C/C++, WebAssembly host modules); strips unused Rust symbols and omits Rust metadata.
- **`staticlib`**: Self-contained static archive (`.a` / `.lib`) bundling Rust dependencies for linking into a non-Rust binary.
- **`proc-macro`**: Procedural macro crate compiled for the host compiler rather than the target triple.
- **CLI Override**: `cargo rustc --lib --crate-type lib,cdylib` (stabilized in Rust 1.64) allows emitting alternate library types for one-off builds without mutating `Cargo.toml`.

### 2.2 Target Auto-Discovery & `required-features`

- **Auto-Discovery Defaults**: Beginning with Rust 2018 edition, `package.autobins`, `package.autoexamples`, `package.autotests`, and `package.autobenches` default to `true` (respected since Rust 1.27; `package.autolib` respected since Rust 1.83). Disabling them (e.g., `autotests = false`) lets a crate organize helper modules under `tests/` without Cargo compiling each file as an independent integration test binary.
- **`required-features`**: Supported on `[[bin]]`, `[[example]]`, `[[test]]`, and `[[bench]]` targets (not applicable to `[lib]`). Cargo skips building/running the target unless all listed features are enabled, avoiding compilation errors when optional dependencies are omitted.
- **Target `name` Rules**: For `[lib]`, `name` defines the Rust crate identifier imported by downstream dependents (hyphens in `package.name` normalize to underscores).

## 3. Architecture & Operational Guardrails

| Hazard                                                        | Root Cause                                                                                 | Guardrail                                                                                                                                 |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------- |
| Integration test build times explode in large workspaces      | Every `.rs` file in `tests/` compiles and links as its own binary under `autotests = true` | Consolidate integration tests into a single `tests/integration/main.rs` harness or explicitly declare `[[test]]` with `autotests = false` |
| Downstream Rust crates fail to link against an FFI-only crate | Setting `crate-type = ["cdylib"]` without including `"rlib"` or `"lib"`                    | Specify `crate-type = ["rlib", "cdylib"]` when the same crate must serve both Rust tests/dependents and C/FFI consumers                   |
| Optional binary fails `cargo test --no-default-features`      | Binary imports optional dependencies without declaring `required-features`                 | Always pair feature-gated `[[bin]]`/`[[example]]`/`[[test]]` targets with explicit `required-features = [...]`                            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Cargo Targets -- The Cargo Book (Rust Documentation)](https://doc.rust-lang.org/cargo/reference/cargo-targets.html)
- [Rust Release Notes (`cdylib` RFC 1510 / `--crate-type`)](https://doc.rust-lang.org/releases.html)
