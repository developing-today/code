# Research Supplement: `cargo metadata --format-version 1` Schema & Compatibility Contract

- **Batch**: `21513-b139` (`code-producer-seat`)
- **Track / Cells**: Track I (`I181`-`I183`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the machine-readable JSON output, `--format-version` pinning, backward-compatibility boundaries, and opaque identifier guarantees from [The Cargo Book: `cargo metadata`](https://doc.rust-lang.org/cargo/commands/cargo-metadata.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Explicit `--format-version` & Dependency Resolution Scope

- **Pinning Format Version**: `cargo metadata` emits workspace member and resolved dependency metadata as JSON on stdout. Because the default schema may evolve in future Cargo versions, callers SHOULD always pass `--format-version 1` to pin expectations.
- **Full Graph vs. `--no-deps`**: By default, `packages` includes all workspace packages **plus** all feature-enabled dependencies in the resolved graph. Passing `--no-deps` restricts `packages` to workspace members only and avoids network/lockfile dependency resolution overhead when only local manifest inspection is needed.

### 2.2 Compatibility Contract & Opaque Identifiers

- **Non-Breaking Schema Evolution Within Format Version 1**: Cargo explicitly reserves the right to make three classes of changes without bumping `--format-version`:
  1. **Adding new JSON fields** to objects as Cargo gains features.
  2. **Adding new values to enum-like string fields**.
  3. **Changing opaque representations**: Internal string syntax of fields such as **Package ID (`id`)** (for example, transitioning from legacy `my-package 0.1.0 (path+file:///...)` to URL-style `file:///path/to/my-package#0.1.0`) and **Source ID** are implementation details. Consumers MUST treat them strictly as opaque unique keys for cross-referencing within the document or passing to `--package`, never parsing their internal string format.

## 3. Architecture & Operational Guardrails

| Hazard                                                   | Root Cause                                                                                                          | Guardrail                                                                                                                                  |
| -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| Tooling breaks on Rust toolchain upgrade                 | Using strict deserialization (`#[serde(deny_unknown_fields)]`) or exhaustive enum matching on `cargo metadata` JSON | Ignore unknown JSON fields, handle unknown enum variants gracefully, or consume via the `cargo_metadata` crate                             |
| Regex parser breaks when Cargo updates Package ID syntax | Splitting `package.id` on whitespace or parentheses to extract crate name/version                                   | Read structured `package.name`, `package.version`, and `package.source` fields directly; treat `package.id` strictly as an opaque join key |
| Slow or network-failing CI lints on workspace manifests  | Running `cargo metadata` without `--no-deps` when only workspace member paths are required                          | Pass `cargo metadata --format-version 1 --no-deps` (or `--offline --locked` when resolved dependencies are needed)                         |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`cargo metadata` -- The Cargo Book (Rust Documentation)](https://doc.rust-lang.org/cargo/commands/cargo-metadata.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Tooling breaks on Rust toolchain upgrade | Using strict deserialization (`#[serde(deny_unknown_fields)]`) or exhaustive enum matching on `cargo metadata` JSON | Ignore unknown JSON fields, handle unknown enum variants gracefully, or consume via the `cargo_metadata` crate |
  | Regex parser breaks when Cargo updates Package ID syntax | Splitting `package.id` on whitespace or parentheses to extract crate name/version | Read structured `package.name`, `package.version`, and `package.source` fields directly; treat `package.id` strictly as an opaque join key |
  | Slow or network-failing CI lints on workspace manifests | Running `cargo metadata` without `--no-deps` when only workspace member paths are required | Pass `cargo metadata --format-version 1 --no-deps` (or `--offline --locked` when resolved dependencies are needed) |
