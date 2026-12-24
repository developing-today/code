# Research Supplement: Rust Reference -- Range Expressions

- **Batch / Track**: `21513-b462` / Track D (`D613-D615`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Rust Reference, "Range expressions": https://doc.rust-lang.org/reference/expressions/range-expr.html
  - Rust RFC 3550 (`new-range`): https://rust-lang.github.io/rfcs/3550-new-range.html

## 1. Range Expression Forms and Standard Types

Rust's `..` and `..=` operators lower directly to six standard library range structs via compiler lang items:

| Syntax        | Expression Form        | Legacy `std::ops` Type       | Interval Semantics  |
| ------------- | ---------------------- | ---------------------------- | ------------------- |
| `start..end`  | `RangeExpr`            | `std::ops::Range`            | `start <= x < end`  |
| `start..`     | `RangeFromExpr`        | `std::ops::RangeFrom`        | `start <= x`        |
| `..end`       | `RangeToExpr`          | `std::ops::RangeTo`          | `x < end`           |
| `..`          | `RangeFullExpr`        | `std::ops::RangeFull`        | Unbounded (`-`)     |
| `start..=end` | `RangeInclusiveExpr`   | `std::ops::RangeInclusive`   | `start <= x <= end` |
| `..=end`      | `RangeToInclusiveExpr` | `std::ops::RangeToInclusive` | `x <= end`          |

An inclusive range with no end bound (`start..=`) is a compile-time error.

## 2. Legacy `Iterator` Design vs. RFC 3550 (`std::range`)

RFC 3550 identifies two ergonomic and representation drawbacks in the original `std::ops::{Range, RangeFrom, RangeInclusive}` types:

1. **`Iterator` vs. `Copy` conflict**: Implementing `Iterator` directly on `Range`, `RangeFrom`, and `RangeInclusive` prevented them from implementing `Copy` safely (a `Copy` iterator silently copies iteration state when passed to adaptors like `.take(3)`).
2. **`RangeInclusive` size overhead**: Tracking exhaustion during iteration required an extra `bool` field inside `std::ops::RangeInclusive`, paying storage overhead even when the range is only stored as bounds and never iterated.

RFC 3550 introduces `std::range::{Range, RangeFrom, RangeInclusive}` (with `Copy` and `IntoIterator` instead of direct `Iterator`, and dedicated `IterRange*` iterator types), eliminating the extra exhaustion `bool` on `RangeInclusive` so it matches the size of `Range`.

## 3. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No Rust source code or crate manifests are modified.
