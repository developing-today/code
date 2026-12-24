# Research Supplement: Rust Tuple and Tuple Indexing Expressions

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b424` / Track D / `D562-D564`
- Primary Source: https://doc.rust-lang.org/reference/expressions/tuple-expr.html

## Overview

In the Rust Reference (`expressions/tuple-expr.html`), tuple expressions are
`ExpressionWithoutBlock` value expressions that evaluate to a newly
constructed tuple value, while tuple indexing expressions (`expr.0`, `expr.1`)
access positional fields of a tuple or tuple struct by integer index.

## Tuple Construction and Syntax Rules

- **Unit tuple**: `()` evaluates to the unit value of type `()` (zero-sized).
- **Single-element tuple**: `(expr,)` requires a trailing comma to distinguish
  a 1-tuple from a grouped expression `(expr)`.
- **Multi-element tuple**: `(e0, e1, ...)` evaluates operand expressions left
  to right before constructing the tuple value; a trailing comma is optional.

## Tuple Indexing and Place-Expression Context

- **Place expression behavior**: A tuple indexing expression (`tuple_expr.0`)
  evaluates its tuple operand in a place expression context (supporting
  mutable borrows, assignments, and partial moves of non-`Copy` fields when
  the base is a place expression).
- **Chained indexing caveat**: Nested tuple indexing such as `(a.0).1` requires
  parentheses or whitespace separation because `a.0.1` lexes `0.1` as a
  floating-point literal token in Rust's lexer.
- **Tuple structs**: Tuple indexing applies identically to tuple struct values
  (e.g., `struct Pair(i32, i32); p.0`).

## Spec-Gen Takeaways

- Preserve the lexer/parser distinction between grouped expressions `(x)` and
  1-tuples `(x,)`, as well as nested tuple indexing `(t.0).1` vs. float token
  `t.0.1`, in grammar and AST test suites.
- Model tuple indexing as a place expression so borrow-checker and move
  analyses track disjoint field borrows (`&mut t.0`, `&mut t.1`) accurately.
