# Research Supplement: Rust Clippy -- Lint Categories, `clippy.toml` & MSRV Gating

- **Batch**: `21513-b115` (`code-producer-seat`)
- **Track / Cells**: Track I (`I148`-`I150`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Clippy lint group semantics, `clippy.toml` discovery precedence, and Minimum Supported Rust Version (MSRV) configuration from [Clippy's Lints -- Rust Documentation](https://doc.rust-lang.org/clippy/lints.html) and [Configuring Clippy -- Rust Documentation](https://doc.rust-lang.org/clippy/configuration.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Lint Categories & Default Levels

- **`clippy::correctness` (Deny by Default)**: The only Clippy group enabled as `deny` by default; triggers on code that is outright wrong or useless and is curated to avoid false positives. Broadly `#[allow]`-ing correctness lints is discouraged.
- **`clippy::suspicious` (Warn by Default)**: Flags code that is very likely buggy, though occasionally intentional; if intentionally retained, suppress locally with a targeted `#[allow(...)]` and a rationale comment.
- **`clippy::complexity`, `clippy::style`, `clippy::perf` (Warn by Default)**: Identify simplifications preserving semantics, idiomatic style improvements, and straightforward performance wins.
- **Opt-In Groups (`pedantic`, `restriction`, `nursery`)**: Allow-by-default groups for stricter checks (`pedantic`), opinionated or contradictory bans (`restriction` -- should be enabled selectively per lint, never as a whole group), and experimental lints (`nursery`).

### 2.2 `clippy.toml` Discovery & MSRV Gating

- **Lookup Order**: Clippy searches for `clippy.toml` or `.clippy.toml` starting from the first defined directory among: (1) `CLIPPY_CONF_DIR`, (2) `CARGO_MANIFEST_DIR`, or (3) the current working directory -- walking up parent directories until a file is found.
- **MSRV Awareness**: Setting `msrv = "1.xx.0"` in `clippy.toml` (or matching `package.rust-version` in `Cargo.toml`) disables Clippy suggestions that rely on language or standard-library features newer than the project's declared MSRV.

## 3. Architecture & Operational Guardrails

| Hazard                                              | Root Cause                                                                              | Guardrail                                                                                                                                         |
| --------------------------------------------------- | --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Contradictory lint failures across workspace crates | Enabling the entire `clippy::restriction` group globally                                | Enable `clippy::restriction` lints individually (e.g., `unwrap_used`, `expect_used`) in `[workspace.lints.clippy]` rather than enabling the group |
| CI lint suggestions breaking MSRV builds            | Clippy suggests newer stdlib APIs without an MSRV configured                            | Declare `package.rust-version` (and/or `msrv` in `clippy.toml`) so Clippy gates suggestions to the supported toolchain                            |
| Unexplained suppression of real bugs                | Applying crate-wide `#![allow(clippy::correctness)]` or `#![allow(clippy::suspicious)]` | Keep `correctness` at `deny`, scope any `#[allow]` to the exact item/expression, and attach a `reason`                                            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Clippy's Lints -- Rust Documentation](https://doc.rust-lang.org/clippy/lints.html)
- [Configuring Clippy -- Rust Documentation](https://doc.rust-lang.org/clippy/configuration.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Contradictory lint failures across workspace crates | Enabling the entire `clippy::restriction` group globally | Enable `clippy::restriction` lints individually (e.g., `unwrap_used`, `expect_used`) in `[workspace.lints.clippy]` rather than enabling the group |
  | CI lint suggestions breaking MSRV builds | Clippy suggests newer stdlib APIs without an MSRV configured | Declare `package.rust-version` (and/or `msrv` in `clippy.toml`) so Clippy gates suggestions to the supported toolchain |
  | Unexplained suppression of real bugs | Applying crate-wide `#![allow(clippy::correctness)]` or `#![allow(clippy::suspicious)]` | Keep `correctness` at `deny`, scope any `#[allow]` to the exact item/expression, and attach a `reason` |
