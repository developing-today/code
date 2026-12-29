# Research Supplement: Rust Reference -- Method-Call Expressions

- **Batch**: `21513-b433` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D574-D576`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - https://doc.rust-lang.org/reference/expressions/method-call-expr.html
  - https://doc.rust-lang.org/reference/expressions.html

## 1. Syntax and Grammar

In The Rust Reference, a `MethodCallExpression` consists of a receiver expression followed by a single dot (`.`), a `PathExprSegment` (the method name plus optional turbofish generic arguments `::<...>`), and a parenthesized `CallParams` argument list:

```text
MethodCallExpression -> Expression . PathExprSegment ( CallParams? )
```

## 2. Evaluation Order and Place/Value Context

- **Left-to-Right Operand Evaluation**: As specified in `[expr.operand-order.operands-before-primary]`, the receiver expression and all argument sub-expressions are evaluated left to right in source order before invoking the resolved method.
- **Receiver Coercion Difference**: Unlike ordinary function call arguments (which undergo standard coercion sites to the formal parameter type), the receiver (`self` parameter) of a method call is resolved via Rust's method lookup algorithm (deref chain + unsized coercion + auto-ref/auto-mut-ref candidate search).

## 3. Method Lookup Algorithm Summary

When resolving `receiver.method(args...)`, the compiler builds a candidate list of receiver types:

1. Start from the receiver's type `T` and repeatedly dereference (`*T` via `Deref` / built-in deref) until no further dereference applies, plus an optional unsized coercion step (e.g., `[T; N]` to `[T]`) at the end of the deref chain.
2. For each candidate type `U` in that ordered chain, check in order:
   - By-value receiver `U`
   - Immutable reference `&U`
   - Mutable reference `&mut U`
3. At each candidate step, inherent methods on the type take precedence over trait methods from traits currently in scope.
4. Once a unique method is selected, the compiler inserts the exact dereference and borrow/autoref adjustments required to match the chosen `self` parameter (and creates a temporary if a value expression is borrowed as a place).

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm primary Rust Reference URLs resolve and check grammar production names against current Rust Reference.
