# Research Supplement: Rust Loop Expressions

- **Batch**: `21513-b399` (Track D, cells `D529-D531`)
- **Primary Source**: The Rust Reference -- Loop expressions: <https://doc.rust-lang.org/reference/expressions/loop-expr.html>

## 1. Loop Forms and Labeled Blocks

The Rust Reference defines four loop expression forms alongside labeled block expressions:

- **Infinite loops (`loop`)**: Repeat indefinitely until exited via `break` (or control-flow divergence such as `return`).
- **Predicate loops (`while`)**: Evaluate a boolean condition before each iteration.
- **Predicate pattern loops (`while let`)**: Match a scrutinee against a pattern before each iteration.
- **Iterator loops (`for`)**: Desugar over `IntoIterator::into_iter` and `Iterator::next`.

## 2. Labels, `break`, and `continue` Semantics

- **Labels & `break`**: All four loop types -- as well as labeled block expressions (`'label: { ... }`) -- support lifetime-syntax labels (`'label:`) and `break` expressions targeting either the innermost enclosing loop or an explicitly named outer label.
- **`continue` Restriction**: All four loop types support `continue` (optionally targeting a loop label), whereas labeled block expressions support `break` only and do not support `continue`.
- **Expression Values**: `loop` expressions and labeled blocks can yield non-unit values via `break <expr>` (or `break 'label <expr>`), while `while`, `while let`, and `for` loops always evaluate to `()` unless they diverge.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Rust Reference URL resolves.
