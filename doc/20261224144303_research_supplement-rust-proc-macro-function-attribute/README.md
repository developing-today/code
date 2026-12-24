# Research Supplement: Rust `#[proc_macro]` Function-Like Procedural Macros

- **Batch / Cells**: `21513-b636` (Track D: `D841-D843`)
- **Primary Source**: The Rust Reference, _Procedural Macros -- Function-like procedural macros_ -- https://doc.rust-lang.org/reference/procedural-macros.html
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Definition and Crate Requirements

The `#[proc_macro]` attribute designates a Rust function as a **function-like procedural macro**. Per the Rust Reference:

- It MUST be defined in a crate compiled with crate type `proc-macro` (in Cargo, `[lib] proc-macro = true`).
- The annotated function MUST be defined in the **root** of the `proc-macro` crate and MUST be publicly visible (`pub`).
- It MUST use the Rust ABI (`fn`, not `extern "C"`) and have the exact signature:
  ```rust
  #[proc_macro]
  pub fn my_macro(input: proc_macro::TokenStream) -> proc_macro::TokenStream
  ```
- A procedural macro cannot be invoked from within the same crate that defines it.

## 2. Invocation Syntax and Valid Expansion Positions

Function-like procedural macros are invoked using standard macro invocation syntax (`path!(...)`, `path![...]`, or `path!{...}`). The input `TokenStream` contains the tokens _inside_ the outer delimiters (excluding the delimiters themselves), and the output `TokenStream` replaces the entire macro invocation.

Valid AST positions for invoking a function-like procedural macro include:

- **Items** (including items inside `extern` blocks)
- **Statements**
- **Expressions**
- **Patterns**
- **Type expressions**
- **Associated items** inside inherent `impl` blocks, trait `impl` blocks, and `trait` definitions

## 3. TokenStream, Hygiene, and Span Semantics

- **Input/Output Representation**: Both input and output use `proc_macro::TokenStream`, composed of `TokenTree` items (`Group`, `Ident`, `Punct`, `Literal`). Balanced delimiters are enforced by the parser before the macro executes.
- **Span and Hygiene**: Each token carries a `Span`. Tokens constructed with `Span::call_site()` resolve identifiers at the macro invocation site (def-site hygiene is not yet stabilized for general `proc_macro` spans; `Span::mixed_site()` mirrors `macro_rules!` hygiene for local bindings while resolving items at call site).
- **Error Reporting**: Idiomatic diagnostics emit `compile_error!(...)` tokens anchored to the offending input `Span` rather than panicking, preserving IDE/compiler span precision.

## 4. Compile-Time Execution Model and Hazards

- Procedural macros execute as compiled host-target native code inside the compiler process during macro expansion.
- They have access to standard library I/O, environment variables, and the filesystem; non-deterministic behavior (reading wall-clock time, network, or untracked files) breaks incremental compilation and build reproducibility.
- Uncaught panics inside a `#[proc_macro]` function are caught by `rustc` and surfaced as compiler errors; infinite loops or deadlocks hang compilation indefinitely.

## 5. Verification Checklist

- Confirm `[lib] proc-macro = true` in `Cargo.toml` and `pub fn` in `src/lib.rs` root.
- Verify no internal crate self-invocation; place integration tests in `tests/` or a separate consumer crate.
- Ensure macro expansion preserves input spans on generated error tokens (`compile_error!`) and avoids untracked filesystem or environment reads.
