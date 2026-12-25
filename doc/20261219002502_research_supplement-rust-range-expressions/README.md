# Research Supplement: Rust Reference Range Expressions (`[expr.range]`) (D490-D492)

- **Batch**: `21513-b370` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Range expressions_ (`[expr.range]`), https://doc.rust-lang.org/reference/expressions/range-expr.html

## 1. Six Standard Range Expression Forms

In Rust, the `..` and `..=` operators construct instances of six distinct `std::ops` structs depending on whether start and/or end operands are present and whether the upper bound is inclusive:

| Grammar Production     | Syntax        | Standard Library Type           | Mathematical Interval |
| ---------------------- | ------------- | ------------------------------- | --------------------- |
| `RangeExpr`            | `start..end`  | `std::ops::Range<T>`            | `start <= x < end`    |
| `RangeFromExpr`        | `start..`     | `std::ops::RangeFrom<T>`        | `start <= x`          |
| `RangeToExpr`          | `..end`       | `std::ops::RangeTo<T>`          | `x < end`             |
| `RangeFullExpr`        | `..`          | `std::ops::RangeFull`           | all `x` (unbounded)   |
| `RangeInclusiveExpr`   | `start..=end` | `std::ops::RangeInclusive<T>`   | `start <= x <= end`   |
| `RangeToInclusiveExpr` | `..=end`      | `std::ops::RangeToInclusive<T>` | `x <= end`            |

## 2. Bounds Abstraction and `RangeBounds<T>`

- **Excluded Lower Bounds**: Rust has no dedicated syntax for `start < x` or `start < x < end`. Callers needing an excluded lower bound construct a tuple `(Bound::Excluded(start), Bound::Included(end))` (or `Excluded` / `Unbounded`), which implements `std::ops::RangeBounds<T>` alongside all six range structs.
- **Slicing and Indexing**: Slice indexing (`&slice[range]`) delegates to `SliceIndex<[T]>`, which is implemented for all six range types. Out-of-bounds indices or inverted ranges (`start > end`) panic at runtime; fallible code should prefer `.get(range)`.
- **Iteration**: `Range<T>`, `RangeFrom<T>`, and `RangeInclusive<T>` implement `Iterator` (for `T: Step` / integer types). `RangeTo`, `RangeToInclusive`, and `RangeFull` do not implement `Iterator` because they have no lower bound.

## 3. Representation and Ergonomics Gotchas

1. **`RangeInclusive<T>` Exhaustion Flag**: Because `start..=T::MAX` cannot increment `start` past `T::MAX` to signal completion, `RangeInclusive<T>` tracks an internal `exhausted: bool` flag, making its size larger than `Range<T>` and preventing `Copy` (note: `Range<T>` is also not `Copy` to avoid iterator-aliasing footguns in loops).
2. **Low Precedence of `..` and `..=`**: Range operators have lower precedence than arithmetic, comparison, and boolean operators, so `a + 1..b + 1` parses as `(a + 1)..(b + 1)`, whereas method calls require parentheses such as `(0..10).contains(&x)`.
3. **Pattern vs. Expression Context**: In patterns, `a..=b`, `a..b`, `a..`, `..b`, and `..=b` are range patterns rather than `std::ops` structs; `..` alone in struct/tuple/slice patterns is a rest pattern, not `RangeFull`.
4. **Generic API Design**: Library functions accepting ranges (e.g., query windows, sub-slice spans, BTree range scans) should accept `impl RangeBounds<T>` rather than concrete `Range<T>` so callers can pass any of the six expression forms or explicit `(Bound<T>, Bound<T>)` tuples.

- **Primary Source**: The Rust Reference, _Range expressions_ (`[expr.range]`), https://doc.rust-lang.org/reference/expressions/range-expr.html
  | Grammar Production | Syntax | Standard Library Type | Mathematical Interval |
  | --- | --- | --- | --- |
  | `RangeExpr` | `start..end` | `std::ops::Range<T>` | `start <= x < end` |
  | `RangeFromExpr` | `start..` | `std::ops::RangeFrom<T>` | `start <= x` |
  | `RangeToExpr` | `..end` | `std::ops::RangeTo<T>` | `x < end` |
  | `RangeFullExpr` | `..` | `std::ops::RangeFull` | all `x` (unbounded) |
  | `RangeInclusiveExpr` | `start..=end` | `std::ops::RangeInclusive<T>` | `start <= x <= end` |
  | `RangeToInclusiveExpr` | `..=end` | `std::ops::RangeToInclusive<T>` | `x <= end` |
