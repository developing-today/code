# Research Supplement: PostgreSQL `seg` Contrib Module

- **Batch**: `21513-b357` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H472`-`H474`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _F.38. seg -- a data type for line segments or floating point intervals_ -- https://www.postgresql.org/docs/current/seg.html

## 1. Data Type Semantics and Significant-Digit Uncertainty (H472)

The `seg` contrib extension (`CREATE EXTENSION seg;`) provides a 1-dimensional floating-point line-segment / interval data type tailored for scientific and laboratory measurements that carry explicit uncertainty and significant-figure precision:

- **Input Syntax Variants**:
  - Point value with implicit precision: `'1.23'` (stores value + significant digits)
  - Closed interval: `'1.2 .. 3.4'` (inclusive bounds)
  - Open/one-sided uncertainty qualifiers: `'< 1.2'`, `'> 3.4'`, `'~ 1.2'` (approximately)
  - Explicit deviation (`+/-` uncertainty): `'1.23(4)'` or `'1.23 +/- 0.04'` (expanded to interval bounds `[1.19, 1.27]` while retaining significant-figure metadata)
- **Precision Limits**: Internally stores endpoints as 32-bit single-precision `float4` (`real`) values along with boundary-type flags and significant-digit counts, so inputs exceeding `float4` precision (~6-7 decimal digits) are subject to single-precision rounding.

## 2. Operators, Functions, and GiST Indexing (H473)

`seg` ships with a full **GiST (`gist_seg_ops`)** operator class enabling indexed range-overlap and containment queries over large interval datasets:

- **Spatial / Interval Operators**:
  - `&&` (overlaps), `@>` (contains), `<@` (contained by)
  - `<<` (strictly left of), `>>` (strictly right of)
  - `&<` (does not extend to the right of), `&>` (does not extend to the left of)
  - `=`, `<>`, `<`, `<=`, `>`, `>=` (standard B-tree ordering for sorting and `GROUP BY`)
- **Accessor Functions**: `seg_lower(seg)`, `seg_upper(seg)`, `seg_center(seg)`, `seg_size(seg)` (returns `float4` width of the interval).
- **Comparison vs. Built-in `numrange`/`float8range`**: Unlike PostgreSQL built-in range types (which support arbitrary-precision `numeric` and open/closed endpoint flags `[)`), `seg` specifically preserves laboratory uncertainty notation (`<`, `>`, `~`, `+/-`) and compact fixed-width `float4` GiST keys.

## 3. Spec-Gen Invariants and Test Targets (H474)

- **Endpoint Ordering Invariant**: A valid `seg` interval enforces `lower <= upper` (inputs where `lower > upper`, such as `'5.0 .. 1.0'`, are rejected at input parsing time with an error).
- **Database & Index Test Targets**:
  1. Verify `'1.0 .. 2.0'::seg && '1.5 .. 3.0'::seg` evaluates to `true` and `'1.0 .. 2.0'::seg << '2.5 .. 3.0'::seg` evaluates to `true`.
  2. Verify `'5.0 .. 1.0'::seg` (inverted bounds) raises a `seg` input syntax/range error.
  3. Verify `seg_lower('1.2 .. 3.4'::seg)`, `seg_upper(...)`, `seg_center(...)`, and `seg_size(...)` return exact `float4` endpoints, midpoint, and width.
  4. Verify a `USING gist (val)` index accelerates `val && '1.5 .. 2.5'::seg` and `val @> '2.0'::seg` queries with identical results to a sequential scan.
- **Primary Source**: PostgreSQL Documentation, _F.38. seg -- a data type for line segments or floating point intervals_ -- https://www.postgresql.org/docs/current/seg.html
