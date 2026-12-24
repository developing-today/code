# Research Supplement: Cargo Feature Resolver Version 2 (`resolver = "2"`)

- **Batch**: `21513-b103` (`code-producer-seat`)
- **Track / Cells**: Track I (`I133`-`I135`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Cargo's `resolver = "2"` feature unification boundaries -- contrasting version 1 global unification with version 2 host/target/dev isolation -- from [The Cargo Book: Dependency Resolution (`Feature resolver version 2`)](https://doc.rust-lang.org/cargo/reference/resolver.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Why `resolver = "1"` Breaks `no_std` and Cross-Compilation

Cargo's legacy `resolver = "1"` unifies every feature enabled on a crate across the entire dependency graph regardless of where it is declared. Specifying `resolver = "2"` (default for Rust 2021+ standalone packages, and **must be set explicitly** on virtual workspace roots prior to `resolver = "3"`) prevents cross-contamination in three exact situations:

1. **Target-Specific Dependencies (`[target.'cfg(...)'.dependencies]`)**: Features enabled under a target-specific `cfg(...)` table (e.g., `[target.'cfg(windows)'.dependencies]`) are **not enabled** when building for a non-matching target (e.g., Linux or `wasm32`).
2. **Host `build-dependencies` and `proc-macro` Crates**: Features enabled on a crate used in `[build-dependencies]` or by a procedural macro (e.g., `log = { version = "0.4", features = ["std"] }` in `build.rs`) are **not unified** into the normal target `[dependencies]` build of that same crate.
3. **`dev-dependencies` Isolation**: Features enabled in `[dev-dependencies]` (e.g., `serde = { version = "1.0", features = ["std"] }` for tests) are **not unified** into normal library/binary builds unless those `dev-dependencies` are actively being built (e.g., during `cargo test`).

### 2.2 Workspace Root Inheritance Gotcha

In a Cargo virtual workspace (a root `Cargo.toml` with `[workspace]` and no `[package]`), Cargo **does not** infer `resolver = "2"` from member editions. Without an explicit `resolver = "2"` (or `"3"`) in `[workspace]`, Cargo silently falls back to `resolver = "1"`, causing host `std` features from proc-macros or `dev-dependencies` to leak into `no_std` or `wasm32` members.

## 3. Architecture & Operational Guardrails

| Hazard                                                                   | Root Cause                                                                                                                | Guardrail                                                                                                                            |
| ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| `no_std` or `wasm32` build fails with `std` symbols unexpectedly enabled | Virtual workspace root omitted `resolver = "2"` (or `"3"`), falling back to `resolver = "1"`                              | Always declare `resolver = "2"` (or `"3"` on Rust 1.84+) explicitly in `[workspace]`                                                 |
| Crate compiles under `cargo test` but fails `cargo build`                | Code in `src/` relies on a feature only enabled via `[dev-dependencies]`                                                  | Run `cargo check --lib --bins` in CI separately from `cargo test` to catch missing normal dependency features                        |
| Double compilation of shared crates increases build times                | `resolver = "2"` intentionally compiles host (`build-dependencies`) and target copies separately when feature sets differ | Accept intentional host/target split for correctness, or align host/target feature sets only where `std` compatibility is guaranteed |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Dependency Resolution (`Feature resolver version 2`) -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/resolver.html)
