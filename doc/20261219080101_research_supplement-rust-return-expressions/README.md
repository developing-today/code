# Research Supplement: The Rust Reference -- Return Expressions (`[expr.return]`)

- Track: Track D (`D511-D513`)
- Batch: `21513-b386`
- Primary Source: The Rust Reference, _Return expressions_ (`[expr.return]`).
- Reference URL: https://doc.rust-lang.org/reference/expressions/return-expr.html

## 1. Syntax and Evaluation Semantics

Return expressions are denoted with the keyword `return` followed by an optional operand expression:

```text
ReturnExpression -> return Expression?
```

Evaluating a `return` expression performs three ordered effects:

1. Evaluates the optional argument expression (or defaults to the unit value `()` when omitted) and moves that value into the designated output location for the current function call.
2. Destroys (drops) the current function's local variables in scope and exits the enclosing function frame immediately.
3. Transfers control back to the caller without executing any remaining expressions in the function body.

## 2. Typing and Divergence

- **Diverging Type (`!`)**: Because a `return` expression never produces a value at its own evaluation site, its type is the never type `!`, which coerces to any expected type in branches (`if`/`match` arms, `let ... else`, or loop bodies).
- **Return Target Boundary**: `return` always targets the innermost enclosing function or closure body (including `async` blocks/functions), never a labeled block or loop expression (which use `break`).
- Primary Source: The Rust Reference, _Return expressions_ (`[expr.return]`).
