# Research Supplement: Rust `#[proc_macro_attribute]` Attribute

- **Track / Cells**: Track D (`D838-D840`)
- **Batch**: `21513-b634` (`offset-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://doc.rust-lang.org/reference/procedural-macros.html

## Overview

The `#[proc_macro_attribute]` attribute defines an attribute procedural macro inside a crate with crate type `proc-macro` (`[lib] proc-macro = true` in Cargo). Attribute macros are invoked as outer attributes on items and transform or replace the annotated item by emitting a new token stream during compilation.

## Syntax and Allowed Function Signature

- **Syntax**: Uses the bare `MetaWord` form (`#[proc_macro_attribute]`) with no arguments.
- **Function Type**: Must be applied to a `pub` function located in the root of the `proc-macro` crate with the Rust ABI and exact signature:
  ```rust
  pub fn my_attr(attr: proc_macro::TokenStream, item: proc_macro::TokenStream) -> proc_macro::TokenStream
  ```
- **Qualifiers and Duplicates**: No other function qualifiers (such as `async`, `unsafe`, or `const`) are permitted, and `#[proc_macro_attribute]` may be specified at most once on a function.
- **Namespace**: Publicly defines the attribute macro in the macro namespace at the root of the crate under the same name as the annotated function.

## Expansion and Execution Model

- Unlike derive macros (which only append new items after an unchanged `struct`, `enum`, or `union`), attribute macros receive both the attribute arguments token stream and the annotated item token stream, and their returned `TokenStream` replaces the original item.
- Procedural macros cannot be invoked from within the `proc-macro` crate that defines them. They execute inside the compiler process with host standard I/O and filesystem access; panics are caught and turned into compiler errors, whereas infinite loops hang compilation.
