# Research Supplement: Rust Array and Index Expressions

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b426` / Track D / `D565-D567`
- Primary Source: https://doc.rust-lang.org/reference/expressions/array-expr.html

## Overview

In the Rust Reference (`expressions/array-expr.html`), array expressions
construct fixed-size arrays `[T; N]` using either an explicit element list or
a repeat expression, while index expressions (`base[index]`) access elements
of arrays, slices, or custom types implementing `core::ops::Index` /
`IndexMut`.

## Two Array Construction Forms

1. **Element list (`[e0, e1, ...]`)**:
   - Evaluates comma-separated expressions of uniform type in source order to
     construct an array of length equal to the element count.
2. **Repeat expression (`[repeat_operand; length_operand]`)**:
   - `length_operand` must be either an inferred const (`_`) or a constant
     expression of type `usize` (e.g., literal or `const` item).
   - When `repeat_operand` is a `const` block or path to a `const` item, it is
     evaluated `length_operand` times (and zero times if `length_operand == 0`),
     allowing non-`Copy` types to initialize arrays safely.
   - Otherwise, `repeat_operand` must have a type implementing `Copy` (or be
     evaluated once and copied `length_operand` times).

## Indexing Semantics and Bounds Checking

- **Zero-based indexing**: Arrays and slices use zero-based `usize` indices;
  out-of-bounds access panics at runtime (and triggers a deny-by-default lint
  when provably out of bounds for constant indices).
- **Place expression context**: Indexing a mutable array or a type implementing
  `IndexMut` evaluates the indexed base in a mutable place expression context
  (while the index operand is evaluated as a value expression), supporting
  in-place assignment (`arr[i] = val`) and automatic deref coercion on the
  base.

## Spec-Gen Takeaways

- Test both `[val; N]` with `Copy` values and `[const { ... }; N]` (including
  `N == 0` non-evaluation) when specifying array initialization behavior.
- Model `Index` / `IndexMut` auto-deref and panic-on-OOB invariants explicitly
  in slice and collection specifications.
