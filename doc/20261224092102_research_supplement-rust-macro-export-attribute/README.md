# Rust `#[macro_export]` Declarative Macro Export Semantics

- **Track / Cells**: Track D (`D826-D828`)
- **Batch**: `21513-b625`
- **Primary Source**:
  - [Macros by Example -- The Rust Reference](https://doc.rust-lang.org/reference/macros-by-example.html)

## Overview

By default, declarative macros defined with `macro_rules!` have only **textual scope** and no **path-based scope**: they are visible only after their definition within the same module (or child modules) unless explicitly lifted. Applying the built-in `#[macro_export]` attribute makes a `macro_rules!` macro publicly available at the **crate root**, granting it path-based scope so both internal modules and downstream crates can invoke or import it by path.

## Scoping and Visibility Mechanics

```rust
#[macro_export]
macro_rules! warn {
    ($message:expr) => {
        eprintln!("WARN: {}", $message)
    };
}
```

- **Crate-root placement**: Regardless of how deeply nested the module containing `macro_rules!` is, `#[macro_export]` introduces a public alias for the macro directly in the crate root (`crate::warn`).
- **Path-based import vs. `macro_use` prelude**:
  - Downstream crates can import exported macros with standard `use my_crate::warn;` paths (Rust 2018+ idiom).
  - Exported macros are also eligible for legacy `#[macro_use] extern crate my_crate;` imports into the `macro_use` prelude.
- **Name resolution precedence**: Within Rust's macro name-resolution order, path-based scope macros and textual-scope macros interact with prelude scopes (`extern`, `tool`, `macro_use`, `std`, and `lang` preludes).
- **Submodule re-export idiom**: When a crate wants to expose a macro under a nested module path rather than cluttering top-level rustdoc, a common pattern is hiding the root symbol (`#[doc(hidden)] #[macro_export] macro_rules! __my_macro { ... }`) and re-exporting it with `#[doc(inline)] pub use crate::__my_macro as my_macro;`.

## Relevance to `developing-today/code`

Clarifies crate-root namespace placement, path-based resolution, and clean submodule re-export patterns for shared declarative macros across workspace crates.
