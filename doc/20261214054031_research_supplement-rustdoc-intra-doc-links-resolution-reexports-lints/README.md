# Research Supplement: Rustdoc Intra-Doc Links -- Scope Resolution, Re-Exports & `rustdoc` Lints

- **Batch**: `21513-b144` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I187`-`I189`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Rustdoc's intra-doc link resolution rules, re-export attribute inheritance, and documentation lint execution boundaries from the official [Rustdoc Book: Linking to items by name](https://doc.rust-lang.org/rustdoc/linking-to-items-by-name.html), [Rustdoc Book: Lints](https://doc.rust-lang.org/rustdoc/lints.html), and [Rustdoc Book: Re-exports](https://doc.rust-lang.org/rustdoc/write-documentation/re-exports.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Intra-Doc Link Resolution & Silent-Ignore Rules

- **Definition-Site Resolution**: Intra-doc links resolve item paths relative to the module where the doc comment is **defined**, even when the item is re-exported elsewhere in the crate.
- **`macro_rules!` Exception**: Because `macro_rules!` macros follow macro scoping rules, intra-doc links inside a `macro_rules!` doc comment resolve relative to the **crate root**, not the module where the macro is declared.
- **Silent Ignore for Non-Link Syntax**: Links that do not look sufficiently like an intra-doc link -- specifically any link containing `/` or `[]` characters -- are silently ignored without emitting a warning even if they fail to resolve.

### 2.2 Re-Export Attribute Inheritance & `rustdoc` Lints

- **Re-Export Inlining**: When rustdoc inlines a re-exported item, most attributes are inherited so the rendered documentation matches the original definition, **except** `#[doc(alias = "...")]`, `#[doc(inline)]`, `#[doc(no_inline)]`, and `#[doc(hidden)]` (which apply to the re-export itself and are not inherited).
- **`rustdoc::broken_intra_doc_links`**: Warns by default and can be promoted to a hard error via `#![deny(rustdoc::broken_intra_doc_links)]` (or `RUSTDOCFLAGS="-D warnings"`).
- **`rustdoc`-Only Execution**: Except for `missing_docs`, rustdoc lints are evaluated **only** when running `rustdoc` (e.g., `cargo doc`), never during `rustc` invocations (`cargo check`, `cargo build`, or `cargo test` without doc builds).

## 3. Architecture & Operational Guardrails

| Hazard                                                        | Root Cause                                                                                                                          | Guardrail                                                                                                                              |
| ------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| Broken doc links slip through CI green builds                 | CI runs `cargo check` / `cargo clippy` / `cargo test` without running `cargo doc`, so `rustdoc::broken_intra_doc_links` never fires | Add `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace` as a required CI gate                                                 |
| Broken links inside `macro_rules!` doc comments               | Using `super::` or relative submodule paths inside a `macro_rules!` doc comment instead of crate-root paths                         | Qualify intra-doc links inside `macro_rules!` from the crate root (`crate::...` or top-level path)                                     |
| Private re-export helpers unexpectedly exposed or mis-aliased | Assuming `#[doc(hidden)]` or `#[doc(alias = "...")]` on a `pub use` re-export transfers onto an inlined item                        | Place `#[doc(hidden)]` / `#[doc(alias = "...")]` directly on the target item or explicitly control visibility with `#[doc(no_inline)]` |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Linking to items by name -- The rustdoc book](https://doc.rust-lang.org/rustdoc/linking-to-items-by-name.html)
- [Lints -- The rustdoc book](https://doc.rust-lang.org/rustdoc/lints.html)
- [Re-exports -- The rustdoc book](https://doc.rust-lang.org/rustdoc/write-documentation/re-exports.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Broken doc links slip through CI green builds | CI runs `cargo check` / `cargo clippy` / `cargo test` without running `cargo doc`, so `rustdoc::broken_intra_doc_links` never fires | Add `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace` as a required CI gate |
  | Broken links inside `macro_rules!` doc comments | Using `super::` or relative submodule paths inside a `macro_rules!` doc comment instead of crate-root paths | Qualify intra-doc links inside `macro_rules!` from the crate root (`crate::...` or top-level path) |
  | Private re-export helpers unexpectedly exposed or mis-aliased | Assuming `#[doc(hidden)]` or `#[doc(alias = "...")]` on a `pub use` re-export transfers onto an inlined item | Place `#[doc(hidden)]` / `#[doc(alias = "...")]` directly on the target item or explicitly control visibility with `#[doc(no_inline)]` |
