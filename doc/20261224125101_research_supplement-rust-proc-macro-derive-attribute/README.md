# Research Supplement: Rust `#[proc_macro_derive]` Attribute

- **Track / Cells**: Track D (`D835-D837`)
- **Batch**: `21513-b632` (`offset-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://doc.rust-lang.org/reference/procedural-macros.html

## Overview

The `#[proc_macro_derive]` attribute defines a custom derive procedural macro in a crate whose crate type is `proc-macro` (configured in Cargo with `[lib] proc-macro = true`). Derive macros are invoked via the `#[derive(...)]` attribute on a `struct`, `enum`, or `union` definition, receive the token stream of that annotated item, and append zero or more newly generated items after the input item within the same module or block.

## Syntax and Helper Attributes

The Rust Reference defines the attribute grammar as:

```text
proc_macro_derive ( DeriveMacroName ( , attributes ( IDENTIFIER , ... ) )? ,? )
```

- `DeriveMacroName` is the identifier publicly exported in the macro namespace at the root of the `proc-macro` crate.
- The optional `attributes(...)` clause declares one or more inert derive macro helper attributes. Helper attributes are visible to the derive macro that declared them (and can be observed by any macro) without being interpreted as standalone active attributes by the compiler.

## Allowed Function Signature and Constraints

- The attribute may only be applied to a `pub` function defined in the crate root with the Rust ABI and signature `fn(proc_macro::TokenStream) -> proc_macro::TokenStream`.
- The function may be marked `const` and may explicitly specify the Rust ABI via `extern`, but it cannot carry other qualifiers such as `async` or `unsafe`.
- `#[proc_macro_derive]` may appear at most once on a given function, and procedural macros cannot be invoked from inside the `proc-macro` crate where they are defined.

## Expansion and Execution Semantics

- Unlike attribute macros, derive macros do not replace the annotated item; they only emit additional items appended after it.
- Derive macro functions execute during compilation with the same host process resources (standard I/O and filesystem access) as `rustc`. Panics are caught by the compiler and reported as compile-time errors, whereas non-terminating loops hang compilation.
