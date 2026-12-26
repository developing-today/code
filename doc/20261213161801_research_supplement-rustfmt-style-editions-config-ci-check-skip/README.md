# Research Supplement: `rustfmt` -- Style Editions, Config Drift & Skip Attributes

- **Batch**: `21513-b117` (`code-producer-seat`)
- **Track / Cells**: Track I (`I151`-`I153`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `rustfmt` configuration semantics, `style_edition` versioning (RFC 3338 / Rust 2024), `cargo fmt` vs. direct `rustfmt` invocation defaults, and selective skip attributes from [Configuring `rustfmt`](https://rust-lang.github.io/rustfmt/), [The Rust Edition Guide: `rustfmt` Style Edition](https://doc.rust-lang.org/edition-guide/rust-2024/rustfmt-style-edition.html), and the [`rustfmt` Repository](https://github.com/rust-lang/rustfmt).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `edition` vs. `style_edition` & Invocation Defaults

- **Parsing vs. Formatting Editions**: In `rustfmt`, `edition` controls the Rust language edition used to parse source files, whereas `style_edition` (introduced via RFC 3338 alongside the Rust 2024 Edition) controls which formatting rule set is applied.
- **`cargo fmt` vs. Direct `rustfmt` Drift**: Running `cargo fmt` infers both `edition` and `style_edition` from `Cargo.toml` unless overridden. Invoking `rustfmt` directly (for example from an editor plugin or standalone CI script) defaults both `edition` and `style_edition` to `2015`, which can produce unexpected diffs or parse failures unless pinned explicitly in `rustfmt.toml` or `.rustfmt.toml`.
- **Unstable Options**: Many advanced `rustfmt.toml` knobs are marked unstable and require a nightly `rustfmt` toolchain (plus `unstable_features = true` or `--unstable-features`); stable CI pipelines should stick to stable options or pin a specific nightly component.

### 2.2 Selective Exclusions (`#[rustfmt::skip]`)

- **Item-Level Skip**: `#[rustfmt::skip]` prevents `rustfmt` from reformatting an annotated item, statement, or block (useful for hand-aligned lookup tables or DSL matrices).
- **Macro & Attribute Filters**: `#[rustfmt::skip::macros(...)]` and `#[rustfmt::skip::attributes(...)]` allow targeted suppression of formatting for specific macro invocations or attributes without disabling formatting for the surrounding module.

## 3. Architecture & Operational Guardrails

| Hazard                                                 | Root Cause                                                                                               | Guardrail                                                                                                            |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| Editor format-on-save fights `cargo fmt --check` in CI | Editor invokes `rustfmt` directly (defaulting to edition/style_edition `2015`) while CI runs `cargo fmt` | Explicitly set `edition` and `style_edition` in `rustfmt.toml` / `.rustfmt.toml` at workspace root                   |
| CI breakage on stable toolchain upgrades               | Adding unstable `rustfmt.toml` options without gating on a pinned nightly toolchain                      | Keep workspace `rustfmt.toml` strictly on stable options, or document and pin the exact nightly toolchain used in CI |
| Overbroad formatting suppression                       | Placing `#[rustfmt::skip]` on entire modules instead of individual tables/macros                         | Scope `#[rustfmt::skip]` to the smallest expression/item or use `#[rustfmt::skip::macros(...)]`                      |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Configuring `rustfmt` -- Rust Project Documentation](https://rust-lang.github.io/rustfmt/)
- [`rustfmt` Style Edition -- The Rust Edition Guide (Rust 2024)](https://doc.rust-lang.org/edition-guide/rust-2024/rustfmt-style-edition.html)
- [`rust-lang/rustfmt` -- GitHub Repository](https://github.com/rust-lang/rustfmt)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Editor format-on-save fights `cargo fmt --check` in CI | Editor invokes `rustfmt` directly (defaulting to edition/style_edition `2015`) while CI runs `cargo fmt` | Explicitly set `edition` and `style_edition` in `rustfmt.toml` / `.rustfmt.toml` at workspace root |
  | CI breakage on stable toolchain upgrades | Adding unstable `rustfmt.toml` options without gating on a pinned nightly toolchain | Keep workspace `rustfmt.toml` strictly on stable options, or document and pin the exact nightly toolchain used in CI |
  | Overbroad formatting suppression | Placing `#[rustfmt::skip]` on entire modules instead of individual tables/macros | Scope `#[rustfmt::skip]` to the smallest expression/item or use `#[rustfmt::skip::macros(...)]` |
