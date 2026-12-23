# Research Supplement: The Rust Reference -- Limits Attributes (`recursion_limit`, `type_length_limit`)

- **Batch / Track**: `21513-b449` / Track D (`D595-D597`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _The Rust Reference -- Attributes: Limits_, `https://doc.rust-lang.org/reference/attributes/limits.html`

## 1. Purpose

The Rust Reference defines two crate-level built-in attributes that bound potentially unbounded compile-time operations: `recursion_limit` and `type_length_limit`. Both use the `MetaNameValueStr` syntax (`#![attr = "N"]`) with a non-negative integer encoded as a string literal.

## 2. The `recursion_limit` Attribute

- **Behavior**: Sets the maximum recursion depth allowed for potentially infinitely recursive compile-time operations, including macro expansion (`macro_rules!`) and auto-dereference chains.
- **Default**: `128` in `rustc`.
- **Example**: `#![recursion_limit = "4"]` causes a recursive macro requiring 5 expansion steps -- or an auto-dereference chain exceeding 4 steps -- to fail compilation with a recursion-limit diagnostic.

## 3. The `type_length_limit` Attribute

- **Behavior**: Sets the maximum number of type substitutions (type elements) permitted when constructing a concrete type during monomorphization (for example, deeply nested generic combinator or future types).
- **Default**: `1048576` (`2^20`) in `rustc`.
- **Enforcement Note**: `rustc` currently enforces `type_length_limit` only when the nightly `-Z enforce-type-length-limit` flag is active (per Rust PR #127670).
- **Allowed Positions and Duplicates**: May only be applied to the crate root; `rustc` ignores it in other positions and lints against invalid placements or duplicate attributes (only the first has effect, and these lints may become hard errors in future releases).

## 4. Specification and Codebase Relevance

- **Macro and Async Combinator Design**: Hitting the default `recursion_limit = "128"` is a signal to refactor deeply recursive `macro_rules!` TT-munchers (for example, using incremental chunking or proc macros) before raising the crate-level limit.
- **Monomorphization Hygiene**: Deeply nested `async`/iterator/tower service types can rapidly grow concrete type-tree sizes; boxing strategic trait-object boundaries keeps monomorphization time and binary size bounded without relying on elevated `type_length_limit` overrides.
