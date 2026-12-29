# Research Supplement: Rust Reference -- Limit Attributes

- **Batch**: `21513-b476` (`code-producer-seat`, Track D: `D631-D633`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Rust Reference, _Limits_: https://doc.rust-lang.org/reference/attributes/limits.html
  - `rustc_session::Limits` API documentation: https://doc.rust-lang.org/beta/nightly-rustc/rustc_session/struct.Limits.html

## Overview

The Rust Reference defines crate-root-only inner attributes that bound compile-time recursion and monomorphized type size in `rustc`. Both attributes use `MetaNameValueStr` syntax (integer value encoded as a string literal) and must be applied at the crate root.

## Attributes and Defaults

1. **`#![recursion_limit = "..."]`**: Sets the maximum compile-time recursion depth for potentially infinitely recursive operations, including `macro_rules!` expansion, auto-dereference chains, and recursive monomorphization. The default limit in `rustc` is `128`.
2. **`#![type_length_limit = "..."]`**: Caps the maximum number of type elements/substitutions allowed when constructing a concrete type during monomorphization. The default limit in `rustc` is `1048576`.
3. **Compiler Session Representation**: Internally, `rustc_session::Limits` stores `recursion_limit` and `type_length_limit` alongside `move_size_limit` (threshold for the `large_assignments` lint) and the internal `pattern_complexity_limit`.

## Relevance to `developing-today/code`

- **Macro-Heavy and Async Combinator Crates**: Deeply nested `tokio::select!`, `serde`, or tower/router type trees can hit the default `128` recursion limit or `1048576` type-length limit; raising them selectively at the crate root should be paired with refactoring runaway combinator nesting or boxing deeply nested futures.
- **Compile-Time Guardrails**: Treating unexpected hits on `recursion_limit` or `type_length_limit` as a signal of accidental O(2^n) macro or generic blowup protects workspace build latency.
