# Rust Reference: Limits Attributes (`recursion_limit` and `type_length_limit`)

- Story: `developing-today/code#21513` (Track D, cells `D784-D786`; parent `#18437`, epic `#20785`)
- Primary Source: The Rust Reference, "Attributes -- Limits" (`https://doc.rust-lang.org/reference/attributes/limits.html`)

## 1. Purpose and Crate-Level Scope

Rust provides two built-in **crate-level inner attributes** that bound potentially exponential or non-terminating compile-time operations inside `rustc`:

- `#![recursion_limit = "<N>"]`
- `#![type_length_limit = "<N>"]`

Both attributes use the `MetaNameValueStr` syntax (the numeric limit is written as a string literal, e.g., `#![recursion_limit = "256"]`), and **must be applied at the crate root** (`lib.rs` or `main.rs`). Applying them on inner modules or items is rejected by the compiler.

## 2. `#![recursion_limit = "..."]`

Sets the maximum nesting depth for recursive compile-time operations. Default value: **`128`**.

Operations governed by `recursion_limit`:

1. **Macro Expansion**: Recursive `macro_rules!` TT-munchers (e.g., `serde_json::json!`, `tokio::select!`, `html!` DSLs) increment depth on each recursive invocation.
2. **Trait Resolution & Coherence**: Deeply nested generic trait bounds (e.g., `Iterator` adapter chains, `tower::Service` layer stacks, `axum` handler extractors, `diesel` query builders) hit `E0275` (_overflow evaluating the requirement_) when obligation solving exceeds the limit.
3. **Auto-Deref Chains**: Deeply nested `Deref` coercions during method lookup.
4. **Const Evaluation / Pattern Depth**: Certain recursive compile-time checks bounded against stack exhaustion.

When exceeded, `rustc` emits an error suggesting `#![recursion_limit = "..."]` (often doubling the current threshold).

## 3. `#![type_length_limit = "..."]`

Sets the maximum number of type substitutions allowed when constructing a single concrete (monomorphized) type during code generation. Default value: **`1048576`** ($2^{20}$).

Why it exists:

- Composing combinator-heavy generic types -- especially nested `async fn` futures, `futures::select!`, or deeply chained iterator/service combinators -- can cause exponential growth in the concrete symbol type tree even when source code is short.
- Without a cap, LLVM IR generation and symbol mangling can exhaust host RAM (`OOM`) or stall CI builds for minutes.
- Hitting `type_length_limit` is a strong signal to **type-erase** an intermediate boundary (e.g., `Box::pin(fut)` / `Pin<Box<dyn Future<...>>>` or `Box<dyn Iterator<...>>`) rather than blindly raising the limit.

## 4. Operational Guardrails

| Symptom                                                 | First Response                                                              | Prefer Over Raising Limit?                                                    |
| ------------------------------------------------------- | --------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| `macro_rules!` TT-muncher exceeds `128`                 | Refactor to incremental batching or proc-macro; raise to `256` if bounded   | Refactor if input size scales unboundedly                                     |
| `tower` / `axum` / `Iterator` trait overflow (`E0275`)  | Check for accidental cyclic `where` bounds before raising `recursion_limit` | Always check for cycles first                                                 |
| `reached the type-length limit while instantiating ...` | Introduce `Box::pin` / `dyn Trait` erasure at an internal boundary          | Yes -- raising `type_length_limit` often worsens compile time and binary size |

## 5. Relevance to `developing-today/code`

In `developing-today/code` Rust services using async middleware (`tower`/`axum`) and macro-heavy schemas, treat any need to raise `#![recursion_limit]` above `256` or touch `#![type_length_limit]` at all as a code-review prompt to inspect for accidental trait cycles or missing `Box::pin` type-erasure boundaries.
