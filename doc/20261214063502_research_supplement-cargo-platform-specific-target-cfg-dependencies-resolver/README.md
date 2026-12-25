# Research Supplement: Cargo Platform-Specific Dependencies (`[target.'cfg(...)'.dependencies]`) & Resolver Semantics

- **Batch**: `21513-b146` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I190`-`I192`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Cargo's `[target.'cfg(...)'.dependencies]` syntax, target-scoped feature activation, and the dependency resolver's all-platforms-enabled resolution model from the official [Cargo Book: Specifying Dependencies](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html) and [Cargo Book: Dependency Resolution](https://doc.rust-lang.org/cargo/reference/resolver.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `[target.'cfg(...)'.dependencies]` Declaration & Feature Isolation

- **Syntax**: Platform-specific dependencies use standard Cargo dependency tables nested under a `[target.<spec>.dependencies]` header, where `<spec>` is either a target triple or a Rust-like `'cfg(...)'` expression (e.g., `[target.'cfg(windows)'.dependencies]` or `[target.'cfg(unix)'.dependencies]`).
- **Target-Scoped Feature Activation**: Under Cargo's feature resolver (v2+), features declared on a platform-specific dependency (such as `[target.'cfg(windows)'.dependencies.common]` enabling `features = ["f2"]`) are **not** enabled when compiling for non-matching platforms. Similarly, features enabled on `build-dependencies` or proc-macros are not unified with the same crate when used as a normal target dependency.

### 2.2 All-Platforms-Enabled Version Resolution & `dev-dependencies` Cycles

- **Platform-Agnostic Lockfile Resolution**: Even though compilation and feature activation respect the active target, Cargo's version resolver resolves `[target]` dependencies **as if all platforms are enabled** (ignoring the platform/`cfg` expression). This keeps `Cargo.lock` deterministic and portable across Linux, macOS, and Windows hosts.
- **Cycle Rules**: Cargo forbids cycles in normal dependency graphs, but **permits cycles involving `dev-dependencies`** (e.g., crate `foo` having a `dev-dependency` on `bar` while `bar` has a normal dependency on `foo`).

## 3. Architecture & Operational Guardrails

| Hazard                                                               | Root Cause                                                                                         | Guardrail                                                                                                                              |
| -------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| Linux CI fails to resolve a Windows-only dependency version conflict | Assuming `[target.'cfg(windows)'.dependencies]` is skipped during `Cargo.lock` resolution on Linux | Remember Cargo resolves all `[target]` tables as if every platform is enabled; keep version ranges compatible across all target tables |
| Unexpected crate downloads in offline/airgapped Linux builds         | `Cargo.lock` includes crates from `[target.'cfg(windows)'.dependencies]` or macOS targets          | Use `cargo vendor` or platform-filtered fetch workflows aware that `Cargo.lock` tracks all target-gated crates                         |
| Unintended feature bleed on legacy Edition 2018 workspaces           | Workspace root defaults to feature resolver v1 if `resolver = "2"` (or `"3"`) is omitted           | Explicitly set `resolver = "2"` (or `"3"` on Rust 1.84+) in virtual workspace `Cargo.toml` manifests                                   |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Specifying Dependencies -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html)
- [Dependency Resolution -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/resolver.html)
