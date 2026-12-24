# Rust `#![type_length_limit]` Crate-Level Monomorphization Limit Attribute

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track D (`D811-D813`)
- Batch: `21513-b614` (`offset-producer-seat`)

## Overview

In Rust, the `#![type_length_limit = "..."]` attribute is a crate-level limit attribute documented in The Rust Reference (`[attributes.limits.type_length_limit]`). It specifies the maximum number of type substitutions permitted when constructing a concrete type during monomorphization, helping bound pathological generic type expansion in deeply nested combinators, async state machines, or type-level encodings.

## Primary Reference Specifications

1. **Syntax (`MetaNameValueStr`)**:
   - The attribute uses `MetaNameValueStr` syntax, where the string literal must parse as a non-negative integer (for example, `#![type_length_limit = "4"]` or `#![type_length_limit = "2097152"]`).
2. **Default Limit**:
   - The default value in `rustc` is `1048576` ($2^{20}$) type elements per concrete monomorphized type.
3. **Enforcement Gate (`-Z enforce-type-length-limit`)**:
   - Per The Rust Reference and Rust PR #127670, `rustc` only actively enforces `#![type_length_limit]` when the nightly `-Z enforce-type-length-limit` compiler flag is enabled. Without that flag, setting the attribute does not abort compilation on large monomorphized types, though the attribute itself remains accepted and validated.
4. **Allowed Positions & Duplicate Handling**:
   - Allowed position: crate root only (`#![type_length_limit = "..."]`). `rustc` ignores uses in non-crate-root positions and emits a lint that may become a hard error in future releases.
   - Duplicates: only the first `type_length_limit` attribute on the crate root takes effect; subsequent occurrences trigger a duplicate-attribute lint that may likewise become a hard error.
5. **Contrast with `#![recursion_limit]`**:
   - While `#![recursion_limit = "..."]` (default `128`) bounds recursive compile-time evaluation depth (macro expansion, auto-dereference, trait obligation recursion), `#![type_length_limit = "..."]` bounds the total size (number of type components/substitutions) of a single monomorphized concrete type.

## Engineering & Diagnostics Guidance

- **Diagnosing Monomorphization Blowups**: Deeply chained iterator adapters, tower/hyper service layers, or nested `async fn` futures can expand into concrete types with hundreds of thousands of type nodes, inflating compile times and LLVM IR size. Testing builds on nightly with `-Z enforce-type-length-limit` and a tighter `#![type_length_limit = "..."]` budget surfaces oversized concrete types early.
- **Mitigation Patterns**: Type-erase hot boundaries with `Box<dyn Trait>`, `Pin<Box<dyn Future<...>>>`, or named wrapper structs rather than indefinitely raising `#![type_length_limit]`.
- **CI Hygiene**: Keep `#![type_length_limit]` declarations exclusively at the crate root (`src/lib.rs` or `src/main.rs`) and avoid duplicate definitions across generated files or conditional modules.

## Primary Sources

- The Rust Reference -- Limits (`type_length_limit` and `recursion_limit`): https://doc.rust-lang.org/reference/attributes/limits.html
