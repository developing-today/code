# Research Supplement: `rustup` Overrides & `rust-toolchain.toml` Precedence

- **Batch**: `21513-b142` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I184`-`I186`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `rustup`'s toolchain selection precedence, ancestor-proximity rules between directory overrides and `rust-toolchain.toml`, and `channel` vs. `path` mutual exclusivity from the official [The rustup book -- Overrides](https://rust-lang.github.io/rustup/overrides.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Five-Level Toolchain Resolution Precedence

When a `rustup` proxy (`cargo`, `rustc`, etc.) runs, it selects the active toolchain in strict priority order (first match wins):

1. **CLI `+toolchain` shorthand** as the first argument (e.g., `cargo +beta test`).
2. **`RUSTUP_TOOLCHAIN` environment variable**.
3. **Directory override** configured via `rustup override set <toolchain>` (stored in `rustup`'s home config and inherited by child directories).
4. **`rust-toolchain.toml` file** discovered by walking up the directory tree toward the filesystem root.
5. **Default toolchain**.

### 2.2 Proximity Exception & `channel` vs. `path` Exclusivity

- **Proximity Tie-Break**: Although directory overrides rank above `rust-toolchain.toml` at the same directory level, both are evaluated by **proximity to the current working directory**. A `rust-toolchain.toml` file located closer to the current directory takes precedence over a `rustup override` attached to a more distant parent directory.
- **`channel` vs. `path` Mutual Exclusivity**: Inside `rust-toolchain.toml`, `channel` and `path` are mutually exclusive because `path` already points directly to a local pre-built toolchain; consequently, `components`, `targets`, and `profile` have no effect when `path` is used.
- **Verification**: Run `rustup show` inside the target directory to inspect the exact resolved toolchain and the override source that selected it; remove stale directory overrides with `rustup override unset`.

## 3. Architecture & Operational Guardrails

| Hazard                                                                                           | Root Cause                                                                                            | Guardrail                                                                                                                            |
| ------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| CI or local developer silently builds with wrong Rust version despite repo `rust-toolchain.toml` | `RUSTUP_TOOLCHAIN` exported in shell/CI environment or a stale `rustup override` set in the repo root | Audit CI runners so `RUSTUP_TOOLCHAIN` is unset when using `rust-toolchain.toml` and verify active toolchain with `rustup show`      |
| Missing `clippy`/`rustfmt` or cross-target silently ignored in `rust-toolchain.toml`             | Combining `path = "..."` with `components`, `targets`, or `profile` directives                        | Use `channel` (never `path`) in committed `rust-toolchain.toml` files when declaring required `components`, `targets`, or `profile`  |
| Monorepo subdirectory unexpectedly switches toolchains                                           | A nested `rust-toolchain.toml` closer to `cwd` overrides a repo-root `rustup override`                | Keep a single canonical `rust-toolchain.toml` at the workspace root unless sub-crates intentionally require distinct pinned channels |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Overrides -- The rustup book](https://rust-lang.github.io/rustup/overrides.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | CI or local developer silently builds with wrong Rust version despite repo `rust-toolchain.toml` | `RUSTUP_TOOLCHAIN` exported in shell/CI environment or a stale `rustup override` set in the repo root | Audit CI runners so `RUSTUP_TOOLCHAIN` is unset when using `rust-toolchain.toml` and verify active toolchain with `rustup show` |
  | Missing `clippy`/`rustfmt` or cross-target silently ignored in `rust-toolchain.toml` | Combining `path = "..."` with `components`, `targets`, or `profile` directives | Use `channel` (never `path`) in committed `rust-toolchain.toml` files when declaring required `components`, `targets`, or `profile` |
  | Monorepo subdirectory unexpectedly switches toolchains | A nested `rust-toolchain.toml` closer to `cwd` overrides a repo-root `rustup override` | Keep a single canonical `rust-toolchain.toml` at the workspace root unless sub-crates intentionally require distinct pinned channels |
