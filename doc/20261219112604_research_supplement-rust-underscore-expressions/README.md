# Research Supplement: The Rust Reference -- Underscore Expressions

- **Batch**: `21513-b392` (Track D, cells `D520-D522`)
- **Primary Sources**:
  - The Rust Reference, _Underscore expressions_ (`[expr.placeholder]`): <https://doc.rust-lang.org/reference/expressions/underscore-expr.html>
  - The Rust Reference, _Expressions_ (`[expr]`): <https://doc.rust-lang.org/reference/expressions.html>

## 1. Syntax and Valid Contexts

An underscore expression (`_`, `[expr.placeholder]`) acts as a write-only placeholder on the left-hand side of a destructuring assignment expression (for example, `(_, y) = (compute_a(), compute_b());` or `_ = expr;`). Unlike wildcard patterns in `let _ = expr;`, underscore expressions are parsed in expression position and are only valid as assignment targets (either standalone or nested inside tuple, slice, or struct destructuring assignment targets).

## 2. Evaluation and Drop Semantics

- **Immediate Drop of Discarded Values**: Assigning to `_` evaluates the right-hand side expression and immediately drops the resulting value at the end of the assignment expression (rather than binding it to a variable that lives until the end of the enclosing block scope).
- **Not a Value Expression**: Reading `_` in value position (such as `let x = _;`) is a compile-time error; `_` cannot be referenced, moved from, or borrowed as a value.
- **Distinction from `let _ = ...` and Type Placeholders**: In `let` bindings, `_` is a wildcard pattern (`Pattern`); in type annotations (`Vec<_>`), `_` is an inferred type; in const-generic positions (`[0; _]`), `_` is an inferred const argument.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Rust Reference URLs resolve.
  - The Rust Reference, *Underscore expressions* (`[expr.placeholder]`): <https://doc.rust-lang.org/reference/expressions/underscore-expr.html>
  - The Rust Reference, *Expressions* (`[expr]`): <https://doc.rust-lang.org/reference/expressions.html>
