# Research Supplement: The Rust Reference -- Array and Index Expressions

- **Batch**: `21513-b390` (Track D, cells `D517-D519`)
- **Primary Source**: The Rust Reference, _Array and index expressions_ (`[expr.array]`): <https://doc.rust-lang.org/reference/expressions/array-expr.html>

## 1. Array Constructor Forms

Array expressions (`[ ArrayElements? ]`) construct fixed-length homogeneous arrays in two syntactic forms:

1. **Element List (`[e1, e2, ...]`)**: Evaluates each comma-separated expression of uniform type in source order and produces an array containing those elements.
2. **Repeat Expression (`[repeat; length]`)**: Evaluates `length` as a compile-time `usize` constant expression (or an inferred const `_`, e.g., `let _: [u8; C] = [0; _];`) and produces an array of `length` elements:
   - When the repeat operand is a `const` block or a path to a `const` item, it is evaluated once per element (and zero times when `length == 0`), so non-`Copy` types can be initialized via const items/blocks.
   - Otherwise, the repeat operand is evaluated once and copied into each slot (requiring `Copy` when `length > 1`).

## 2. Index Expressions (`expr[index]`)

- **Built-in Arrays and Slices**: Zero-based `usize` indexing produces a place expression (assignable when the container is mutable). Constant indices on fixed-size arrays can be bounds-checked at compile time; dynamic indices perform a runtime bounds check that panics on out-of-bounds access.
- **Trait Extensibility**: User-defined types customize `expr[index]` behavior by implementing `core::ops::Index` and `core::ops::IndexMut`.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Rust Reference URL resolves.

- **Primary Source**: The Rust Reference, _Array and index expressions_ (`[expr.array]`): <https://doc.rust-lang.org/reference/expressions/array-expr.html>
