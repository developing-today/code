# Research Supplement: Rust Await Expressions

- **Batch**: `21513-b401` (Track D, cells `D532-D534`)
- **Primary Sources**:
  - The Rust Reference -- Await expressions: <https://doc.rust-lang.org/reference/expressions/await-expr.html>
  - The Rust Reference -- Block expressions (async contexts): <https://doc.rust-lang.org/reference/expressions/block-expr.html>

## 1. Async Context Requirement and Expression Grammar

In the Rust Reference, `AwaitExpression` is a postfix expression (`<expr>.await`, categorized under `ExpressionWithoutBlock`) that suspends execution of the current async task until the target future resolves. An `await` expression is valid only inside an **async context**, which is established by `async` blocks (`async { ... }`, `async move { ... }`), `async fn` bodies (whose semantics are defined in terms of async blocks), and `async` closures (`async |...| { ... }`).

## 2. State-Machine Lowering and Control-Flow Boundaries

- **Future Generation**: Each `async` block evaluates immediately to an anonymous type implementing `std::future::Future` whose unspecified layout behaves roughly like an enum with one variant per `.await` suspension point holding the live state needed to resume.
- **Control-Flow Isolation**: Because `async` blocks act as a function boundary (like closures), `return <expr>` and the `?` operator inside an async block complete the generated future's output rather than returning from the enclosing synchronous function.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Rust Reference URLs resolve.
