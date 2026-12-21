# Research Supplement: Rust Closure Expressions and Capture Precision

- **Batch**: `21513-b395` (Track D, cells `D523-D525`)
- **Primary Sources**:
  - The Rust Reference -- Closure expressions (`[expr.closure]`): <https://doc.rust-lang.org/reference/expressions/closure-expr.html>
  - The Rust Reference -- Closure types (`[type.closure]`): <https://doc.rust-lang.org/reference/types/closure.html>

## 1. Anonymous Closure Types and Capture Modes

Evaluating a closure expression (`[expr.closure]`) produces a value of a unique, anonymous closure type that is equivalent to a struct storing the captured environment. Each captured place is bound with one of three capture modes:

- **`ImmBorrow`**: Shared reference (`&T`) to the captured place.
- **`MutBorrow`**: Exclusive mutable reference (`&mut T`) to the captured place.
- **`ByValue`**: Move or copy of the value into the closure struct (forced for all referenced outer places when `move` is specified, or inferred when the body consumes a non-`Copy` value).

## 2. Disjoint Capture Path Precision (`[type.closure.capture.precision]`)

Rust captures the minimal disjoint path needed by the closure body rather than always capturing the entire root variable, subject to specific precision rules:

- **Wildcard Pattern Bindings**: Wildcard bindings such as `let _ = x;` or `match x { _ => () }` do not capture `x` at all (though `x` must still be initialized at the closure definition site).
- **Discriminant Reads**: Inspecting an enum discriminant captures the place by `ImmBorrow` rather than moving it.
- **Arrays and Slices**: Partial captures of individual elements of an array or slice are not supported -- capturing an indexed element captures the entire array or slice. However, matching a fixed-length array against a wildcard slice pattern such as `[_]` does not capture the array.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Rust Reference URLs resolve.
