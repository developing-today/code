# Research Supplement: `rustc` -- `#[inline]` Attributes, Cross-Crate MIR Reachability & Monomorphization Codegen

- **Batch**: `21513-b128` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I166`-`I168`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `rustc` inline attribute semantics, cross-crate MIR reachability, and monomorphization codegen-unit mechanics from [The Rust Reference: Code Generation Attributes](https://doc.rust-lang.org/reference/attributes/codegen.html), [`rustc_passes::reachable`](https://doc.rust-lang.org/beta/nightly-rustc/rustc_passes/reachable/index.html), and [`rustc_monomorphize::collector`](https://doc.rust-lang.org/beta/nightly-rustc/rustc_monomorphize/collector/index.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `#[inline]` Attribute Modes & Placement Rules

- **Three Hint Modes**: The Rust Reference defines `#[inline]` (suggest inline expansion), `#[inline(always)]` (strongly suggest always inlining), and `#[inline(never)]` (suggest never inlining). In **every** form, the attribute is an optimization hint that the compiler may ignore.
- **Valid Targets & Precedence**: `inline` applies only to functions with bodies (free functions, inherent/trait impl methods, trait methods with a default definition, closures, and async blocks in statement position). Only the **first** `#[inline]` attribute on a function has effect; duplicate uses trigger a lint. On a trait definition, `#[inline]` applies only to the default method body, not overriding impls.

### 2.2 Cross-Crate MIR Reachability & Monomorphization Collection

- **Why Non-Generic Cross-Crate Functions Need `#[inline]`**: In `rustc_passes::reachable`, reachability traversal stops at a monomorphic non-`const` function that does not request cross-crate inlining -- that function is compiled once into its defining crate's object code. Without LTO, downstream crates cannot inline it because its MIR is not exported for downstream codegen.
- **Downstream Mono Items**: When a non-generic function is marked `#[inline]` (or is generic), `rustc` encodes its runtime MIR in crate metadata (`rlib`). During downstream compilation, `rustc_monomorphize::collector` sees that external MIR is available and instantiates a local mono item inside the caller's codegen unit (CGU), enabling cross-crate inlining without full LTO at the cost of duplicating codegen work across downstream crates.

## 3. Architecture & Operational Guardrails

| Hazard                                                                    | Root Cause                                                                                    | Guardrail                                                                                                                  |
| ------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| Missing hot-path inlining across workspace crates without LTO             | Small monomorphic helper functions in library crates omit `#[inline]`, preventing MIR export  | Mark small, frequently called cross-crate getters/wrappers `#[inline]` (prefer plain `#[inline]` over `#[inline(always)]`) |
| Compile-time & binary bloat from indiscriminate `#[inline]`               | Exporting MIR for large functions causes every downstream caller CGU to re-codegen them       | Reserve `#[inline]` for small hot functions; use `#[inline(never)]` on cold error-formatting paths to shrink hot callers   |
| Misplaced `#[inline]` on trait declarations expecting impls to inherit it | Trait-level `#[inline]` only affects the default method body, never concrete `impl` overrides | Place `#[inline]` directly on the concrete `impl` method bodies where cross-crate inlining is desired                      |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Code Generation Attributes -- The Rust Reference](https://doc.rust-lang.org/reference/attributes/codegen.html)
- [`rustc_passes::reachable` -- Rustc Dev / Nightly Docs](https://doc.rust-lang.org/beta/nightly-rustc/rustc_passes/reachable/index.html)
- [`rustc_monomorphize::collector` -- Rustc Dev / Nightly Docs](https://doc.rust-lang.org/beta/nightly-rustc/rustc_monomorphize/collector/index.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Missing hot-path inlining across workspace crates without LTO | Small monomorphic helper functions in library crates omit `#[inline]`, preventing MIR export | Mark small, frequently called cross-crate getters/wrappers `#[inline]` (prefer plain `#[inline]` over `#[inline(always)]`) |
  | Compile-time & binary bloat from indiscriminate `#[inline]` | Exporting MIR for large functions causes every downstream caller CGU to re-codegen them | Reserve `#[inline]` for small hot functions; use `#[inline(never)]` on cold error-formatting paths to shrink hot callers |
  | Misplaced `#[inline]` on trait declarations expecting impls to inherit it | Trait-level `#[inline]` only affects the default method body, never concrete `impl` overrides | Place `#[inline]` directly on the concrete `impl` method bodies where cross-crate inlining is desired |
