# Research Supplement: Rust Range Expressions

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b422` / Track D / `D559-D561`
- Primary Source: https://doc.rust-lang.org/reference/expressions/range-expr.html

## Overview

In the Rust Reference (`expressions/range-expr.html`), range expressions are
`ExpressionWithoutBlock` value expressions built from the `..` and `..=`
operators that construct standard library range structs in `std::ops`
(`core::ops`). Each range form encodes half-open, inclusive, or unbounded
interval semantics without allocating heap state.

## Six Range Expression Forms

1. `start..end` (`RangeExpr`): constructs `std::ops::Range { start, end }`,
   representing the half-open interval `start <= x < end`.
2. `start..` (`RangeFromExpr`): constructs `std::ops::RangeFrom { start }`,
   representing the lower-bounded interval `start <= x`.
3. `..end` (`RangeToExpr`): constructs `std::ops::RangeTo { end }`,
   representing the upper-bounded half-open interval `x < end`.
4. `..` (`RangeFullExpr`): constructs `std::ops::RangeFull`, representing an
   unbounded interval across all elements.
5. `start..=end` (`RangeInclusiveExpr`): constructs
   `std::ops::RangeInclusive::new(start, end)`, representing the closed
   interval `start <= x <= end`.
6. `..=end` (`RangeToInclusiveExpr`): constructs
   `std::ops::RangeToInclusive { end }`, representing the closed
   upper-bounded interval `x <= end`.

## Evaluation and Grammar Properties

- **Operand evaluation**: When both bounds are present (`start..end` and
  `start..=end`), operands are evaluated left to right before constructing the
  range struct.
- **Precedence**: Range operators have lower precedence than arithmetic,
  comparison, and boolean operators, and are non-associative; chaining ranges
  without parentheses is a syntax error.
- **Slicing and iteration**: `core::slice::SliceIndex` implements indexing for
  `Range<usize>`, `RangeFrom<usize>`, `RangeTo<usize>`, `RangeFull`,
  `RangeInclusive<usize>`, and `RangeToInclusive<usize>`, while `Range`,
  `RangeFrom`, and `RangeInclusive` implement `Iterator` when their bound type
  implements `Step`.

## Spec-Gen Takeaways

- Keep half-open (`..`) vs. inclusive (`..=`) boundary invariants explicit in
  generated specification tables so off-by-one and `usize::MAX` overflow cases
  in `RangeInclusive` are tested distinctly.
- Treat `RangeFull` (`..`) as a zero-sized type (ZST) when modeling slice
  borrowing and generic `RangeBounds<T>` trait bounds.
