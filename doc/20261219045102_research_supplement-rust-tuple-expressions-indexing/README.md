# Research Supplement: Rust Reference -- Tuple and Tuple Indexing Expressions (D502-D504)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b379` / `D502-D504` (Track D)
- **Primary Sources**:
  - The Rust Reference, _Tuple expressions_: https://doc.rust-lang.org/reference/expressions/tuple-expr.html
  - The Rust Reference, _Expressions_: https://doc.rust-lang.org/reference/expressions.html
  - The Rust Reference, _Syntax Index_: https://doc.rust-lang.org/reference/syntax-index.html

## 1. Tuple Construction Syntax and Evaluation Order

A `TupleExpression` constructs a tuple value from a parenthesized, comma-separated sequence of expressions:

- **Unit Tuple**: `()` constructs the zero-element unit value of type `()`.
- **Single-Element Tuple**: `(expr,)` requires a trailing comma to disambiguate a 1-tuple from a grouped parenthesized expression `(expr)`.
- **Multi-Element Tuple**: `(e0, e1, ...)` accepts an optional trailing comma.
- **Evaluation Order**: Tuple operand expressions are evaluated strictly left-to-right before constructing the tuple value (`expr.operand-order.operands-before-primary`), ensuring deterministic side-effect ordering and drop-order initialization.

## 2. Tuple Indexing Expressions and Place Context

A `TupleIndexingExpression` accesses a field of a tuple or tuple struct using dot notation followed by a decimal tuple index (`expr.0`, `expr.1`, ...):

- **Place Expression Context**: The tuple operand of a tuple indexing expression is evaluated in a **place expression context**.
- **Disjoint Field Borrowing and Moves**: Because the base operand is a place expression, Rust's borrow checker permits disjoint borrows (`&mut t.0` and `&mut t.1` simultaneously) and partial moves out of individual tuple elements without moving the entire tuple.
- **Value Operand Promotion**: If a value expression (temporary) is indexed directly (for example, `make_tuple().0`), Rust promotes the operand into a temporary place before projecting the indexed field.

## 3. Architecture and Verification Notes

- When designing macro rules that emit tuples from variadic repetitions, always handle the 1-element case with a trailing comma (`($e,)`) so single-element invocations do not silently collapse into grouped expressions.
- For chained nested tuple indexing (`x.0.1`), note that Rust's lexer tokenizes `0.1` as a float literal; insert whitespace or parentheses (`(x.0).1`) so the parser sees two tuple-index projections.
  - The Rust Reference, *Tuple expressions*: https://doc.rust-lang.org/reference/expressions/tuple-expr.html
  - The Rust Reference, *Expressions*: https://doc.rust-lang.org/reference/expressions.html
  - The Rust Reference, *Syntax Index*: https://doc.rust-lang.org/reference/syntax-index.html
