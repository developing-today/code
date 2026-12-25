# Research Supplement: The Rust Reference -- Await Expressions

- **Batch**: `21513-b388` (Track D, cells `D514-D516`)
- **Primary Sources**:
  - The Rust Reference, _Await expressions_ (`[expr.await]`): <https://doc.rust-lang.org/reference/expressions/await-expr.html>
  - The Rust Reference, _Block expressions -- async blocks_: <https://doc.rust-lang.org/reference/expressions/block-expr.html>

## 1. Syntax and Context Restrictions

An await expression uses postfix dot syntax (`Expression . await`), binding at the same precedence level as field access, tuple indexing, and method calls. Because `.await` suspends the enclosing state machine, it is valid only inside an **async context** -- namely an `async fn` body, an `async` block (`async { .. }` / `async move { .. }`), or an `async` closure (`async |..| { .. }`), available since Rust 2018.

## 2. Evaluation Semantics

1. **Operand Conversion**: The operand expression is evaluated and converted into a `Future` via `IntoFuture::into_future`.
2. **Polling Loop**: The resulting future is pinned and polled with the `task::Context` passed into the enclosing async context when that outer future was polled:
   - On `Poll::Pending`, the outer async context yields `Poll::Pending` to its caller and preserves live state across the suspension point.
   - On `Poll::Ready(val)`, the await expression evaluates to `val` and execution resumes immediately after `.await`.
3. **State Machine Representation**: `rustc` lowers an async context into an anonymous `Future` type whose layout is unspecified (conceptually an enum with one variant per await point holding the live variables needed to resume).
4. **Control-Flow Boundary**: Inside an async block or `async fn`, `return` and `?` complete the generated future's output rather than returning from an outer synchronous function.

## 3. Relevance to `developing-today/code`

Understanding postfix `.await` desugaring, `Context` propagation, and enum-like state-machine sizing across await points informs async service ergonomics and stack/future-size hygiene in Rust crates.

## 4. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Rust Reference URLs resolve.
  - The Rust Reference, *Await expressions* (`[expr.await]`): <https://doc.rust-lang.org/reference/expressions/await-expr.html>
  - The Rust Reference, *Block expressions -- async blocks*: <https://doc.rust-lang.org/reference/expressions/block-expr.html>
