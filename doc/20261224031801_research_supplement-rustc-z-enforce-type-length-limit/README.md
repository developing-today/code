# Research Supplement: `rustc -Z enforce-type-length-limit`

- **Batch**: `21513-b613` (`Track I`, cells `I808-I810`, backfill for released `21513-b612`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - The Rust Reference: Limits (`type_length_limit` and `-Z enforce-type-length-limit`) -- https://doc.rust-lang.org/reference/attributes/limits.html
  - `rust-lang/rust` Issue #142646 (`-Z help` flag inventory) -- https://github.com/rust-lang/rust/issues/142646

## 1. Purpose and Relationship to `#![type_length_limit]`

The crate-root attribute `#![type_length_limit = "<N>"]` sets the maximum number of type substitutions allowed when constructing a concrete type during monomorphization (with a default `rustc` limit of `1048576`). Following Rust PR #127670, `rustc` no longer enforces `type_length_limit` by default on stable builds; instead, enforcement is gated behind the nightly unstable compiler flag `-Z enforce-type-length-limit`.

## 2. Syntax and Behavior

- **Flag Form**: `-Z enforce-type-length-limit=<val>` (boolean flag on nightly `rustc`).
- **Active Enforcement**: When enabled, `rustc` counts type substitutions during monomorphization against the crate's `type_length_limit` value (e.g., `#![type_length_limit = "4"]`) and fails compilation if a concrete monomorphized type such as `f::<((((i32,), i32), i32), i32)>` exceeds the configured threshold.
- **Default Disabled State**: Without `-Z enforce-type-length-limit`, `#![type_length_limit = "..."]` is still parsed and validated (non-negative integer string, crate-root only, first-use precedence with duplicate lints), but does not abort monomorphization.

## 3. Practical Use Cases

Nightly users and compiler contributors enable `-Z enforce-type-length-limit` to catch exponential type-nesting regressions in deeply nested iterator, async `Future`, or parser-combinator chains before they trigger excessive compile times or memory exhaustion during LLVM codegen.
