# Research Supplement: The Rust Reference -- Underscore Expressions (`_`)

- **Track / Cells**: Track D (`D757-D759`)
- **Batch**: `21513-b570` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**:
  - [Underscore expressions -- The Rust Reference](https://doc.rust-lang.org/reference/expressions/underscore-expr.html)

## 1. Syntax and Semantics

An underscore expression, denoted by the symbol `_`, acts as a discard placeholder in a **destructuring assignment** (including plain assignment `_ = expr;`, tuple destructuring `(_, x) = pair;`, slice destructuring `[_, second] = arr;`, and struct destructuring `Point { x, y: _ } = p;`).

When an assignment evaluates a right-hand-side subexpression whose corresponding left-hand-side position is `_`, the right-hand-side value is evaluated (preserving side effects) and then immediately dropped without binding it to a variable.

## 2. Positional Restrictions

Underscore expressions are **not** general-purpose value expressions:

- They may **only** appear on the left-hand side of an assignment expression (either as the entire left-hand operand or nested inside a destructuring assignment target).
- Using `_` as a standalone value expression on the right-hand side (for example, `let x = _;`) is a compile-time error.
- Unlike `let _ = expr;` (where `_` is a **wildcard pattern** in a `let` statement), `_ = expr;` uses an **underscore expression** as the assignee of an assignment expression.

## 3. Drop Timing and Refactoring Takeaways

1. **Immediate drop on discard**: Assigning to `_` drops the discarded temporary at the end of the assignment statement (consistent with `let _ = expr;`), rather than keeping it alive until the end of the enclosing lexical scope as a named binding like `let _unused = expr;` would.
2. **RAII guard pitfall**: Because `_ = lock.lock();` drops the returned guard immediately, callers holding mutex guards or scope-exit tokens must bind them to a named variable (`let _guard = ...;`) instead of discarding via an underscore expression.
