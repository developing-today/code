# Research Supplement: Rust Reference Underscore Expressions (D535-D537)

- **Batch**: `21513-b404` (`code-producer-seat`)
- **Track**: Track D (`D535-D537`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `1a0ef4cf9e5806a8b304f5fe70394748fee3ec82`
- **Primary Sources**:
  - The Rust Reference, Underscore expressions: https://doc.rust-lang.org/reference/expressions/underscore-expr.html
  - The Rust Reference, Expressions: https://doc.rust-lang.org/reference/expressions.html

## 1. Specification Summary

In The Rust Reference, an **underscore expression** (`_`) is classified under `ExpressionWithoutBlock` and denotes a placeholder in a **destructuring assignment**. Unlike wildcard patterns in `let` bindings or `match` arms, an underscore expression exists in expression syntax specifically so that the left-hand side of an assignment expression can discard selected components of a tuple, slice, or struct value without naming a temporary binding.

## 2. Assignee-Expression Grammar and Placement Rules

1. **Restricted Position**: Underscore expressions may only appear on the left-hand side of an assignment expression (an **assignee expression** position), either directly (`_ = expr;`) or nested within a compound assignee expression such as a tuple, slice, or struct destructuring assignment.
2. **Assignee Expression Family**: In the Rust Reference expression model, assignee expressions encompass place expressions, underscore expressions (`_`), tuples/slices/structs composed of assignee expressions, and unit structs.
3. **Evaluation and Discard Semantics**: Assigning to `_` evaluates the right-hand side expression and immediately discards the resulting value rather than binding it to a local variable for the remainder of the lexical scope. This distinguishes `_ = val;` from `let _x = val;` when drop timing matters for RAII guards or resource handles.

## 3. Relevance to `developing-today/code`

- **Parser and AST Modeling**: Any Rust-like or Roc/id expression grammar that supports destructuring assignment must distinguish valid assignee-expression positions from general value-expression positions so `_` is rejected in ordinary value contexts while accepted on the left-hand side of assignments.
- **Drop-Order Predictability**: Treating `_` as an immediate-discard assignee sink provides deterministic resource release in generated or hand-authored Rust code where ignoring a return value should not extend a lock or guard lifetime to the end of the enclosing block.
