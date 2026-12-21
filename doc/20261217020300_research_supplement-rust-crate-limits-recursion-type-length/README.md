# Research Supplement: Rust Crate Limit Attributes (`#![recursion_limit]` and `#![type_length_limit]`)

- **Batch**: `21513-b278`
- **Track / Cells**: Track D (`D367`-`D369`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Purpose: Bounding Compile-Time Termination

The Rust compiler (`rustc`) enforces crate-level resource guardrails via inner attributes (`#![...]`) to terminate runaway macro expansions, recursive trait-solver evaluations, deep auto-dereference chains, and combinatorial monomorphized type trees before exhausting host memory or stack space.

| Attribute                     | Syntax                               | Default (`rustc`)    | Governed Compile-Time Operations                                                                                                                                          |
| ----------------------------- | ------------------------------------ | -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `#![recursion_limit = "N"]`   | MetaNameValueStr with integer string | `128`                | Maximum depth for potentially infinitely-recursive compile-time operations, including `macro_rules!` expansion, auto-dereference chains, and trait-obligation evaluation. |
| `#![type_length_limit = "N"]` | MetaNameValueStr with integer string | `1048576` ($2^{20}$) | Maximum number of type substitutions made when constructing a concrete monomorphized type (common in deeply nested `async`/`Future` or iterator combinator chains).       |

## 2. Scope and Application Rules

- **Crate Root Only**: Both attributes must be applied as inner attributes (`#![...]`) at the crate root (`src/lib.rs` or `src/main.rs`). Placing them on submodules or individual functions is rejected.
- **No Transitive Propagation**: Raising `#![recursion_limit]` in a library crate does **not** automatically raise the limit for downstream crates invoking that library's macros or deeply nested generic types. Downstream callers hitting the limit must either set the attribute in their own crate root or box/type-erase intermediate combinators.

## 3. Diagnostic Triage and Ergonomic Alternatives

1. **Before Raising `#![recursion_limit]`**: Check whether a `macro_rules!` TT-muncher can be rewritten into a flat repetition (`$(...)*`) or push-down accumulator, which reduces macro expansion depth from $O(N)$ to $O(1)$ and improves compile times.
2. **Before Raising `#![type_length_limit]`**: In deeply chained `async fn` / `tower::Service` / iterator pipelines, introducing a small number of `Pin<Box<dyn Future<...>>>` boundaries or named wrapper structs dramatically shrinks monomorphized symbol sizes and LLVM IR compile times.
3. **Documenting Intentional Overrides**: Whenever a crate sets `#![recursion_limit = "256"]` (for example, `serde_json::json!` or large parser combinators), record the specific macro or trait-solver trigger in a comment next to the attribute so future refactors can lower it back toward the default.

## 4. Primary Sources

- [The Rust Reference: Limits Attributes](https://doc.rust-lang.org/reference/attributes/limits.html)
