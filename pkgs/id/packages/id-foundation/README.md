# id-foundation

Use the same integer calculations and text conventions in a CLI, web form or
headless replay. Set `foundation: "../id-foundation/package.roc"` in a sibling
package's manifest. Import the modules individually.

```roc
import foundation.Decimal
import foundation.Duration
import foundation.Ratio

expect Decimal.parse("12.3", 2) == Ok(1230)
expect Decimal.format(1230, 2) == Ok("12.30")
expect Ratio.compare(1230, 4, 990, 3) == Ok(Less)
expect Duration.format(3661) == "1:01:01"
```

- **Ascii**, **JsonString** and **Sat** are the primitives that sibling
  packages import instead of copying: bounds-safe `Ascii.byte_at`, whitespace
  `Ascii.trim`, `JsonString.quote` for a JSON string literal, and saturating
  `Sat.add`, `Sat.sub`, `Sat.min` and `Sat.max` over U64 (#32030).

- **Decimal** stores unsigned fixed-point amounts in a U64. Choose 0–19 places.
  Inputs are 1–64 UTF-8 bytes of ASCII digits with an optional point and digits
  on both sides. Extra places, including trailing zeros, fail with `Precision`.
  Formatting always writes the requested places (or use `format_trimmed` to
  strip trailing fractional zeros), while `scale_factor`, `whole_part`,
  `fractional_part`, `from_parts` (`InvalidScale` / `Precision` / `Overflow`),
  `add_checked` (`Overflow`), `sub_checked` (`Underflow`), and `rescale`
  (`InvalidScale` / `Precision` / `Overflow`), `abs_diff`, `mul_u64_checked`
  (`Overflow`), `div_u64_checked` (`DivisionByZero`), `div_u64_exact`
  (`DivisionByZero` / `Precision`), and `sum_checked` (`Overflow`) manipulate
  scaled values. Use
  id-portions for its narrower
  six-digit input policy and sentinel contract.
- **Ratio** compares two fractions exactly by Euclidean division, even where a
  cross product would overflow. `reduce` returns coprime terms, `nearest` rounds ties upward, `floor` /
  `ceil` round down or up, `is_equal` checks exact equality, `invert` flips
  a fraction, `is_zero` checks for a zero numerator, `is_whole` checks for
  exact divisibility, and `min` / `max` select the smaller or larger fraction
  without overflowing cross products (left wins ties). Additional helpers
  include `is_proper`, `is_between` (`ZeroDenominator` / `InvertedBounds`),
  `clamp` (`ZeroDenominator` / `InvertedBounds`), and `whole_and_remainder`
  (`{ whole, remainder }`), `from_whole`, `is_reduced`, `compare_fractions`,
  `scale_floor`, `percent_floor`, `basis_points_floor`, `is_unit`, and
  `complement` (`ExceedsOne`). A zero denominator returns `ZeroDenominator`.
- **Duration** uses whole seconds. `parts` decomposes elapsed seconds into
  `Parts` (`{ hours, minutes, seconds }`), and `from_hms` validates minutes and seconds in
  0–59 with overflow checking (`InvalidDuration` / `Overflow`). `parse` requires
  unsigned hours and two digits each for minutes and seconds in 00–59, up to 26
  total bytes. Hours can exceed 23. Also exposes `is_zero`, `add_saturating`,
  `sub_saturating`, `scale_saturating`, `diff`, `clamp`, `from_minutes`
  (`Overflow`), `from_hours` (`Overflow`), `from_days` (`Overflow`), `from_weeks` (`Overflow`),
  `to_minutes_floor`, `to_hours_floor`, `to_days_floor`, `to_weeks_floor`,
  `to_minutes_ceil`, `to_hours_ceil`, `to_days_ceil`, `to_weeks_ceil`,
  `quantize_floor`, `quantize_ceil`, `remaining`, `progress_permille` (`0..1000`),
  `sum_saturating`, `div_ceil` (`DivideByZero`), `is_within` (inclusive range
  check), `split_days` (`{ days, remainder }`), `from_millis_floor`,
  `from_millis_ceil`, `to_millis` (`Overflow`), `format_human` (concise unit
  suffixes such as `"0s"` or `"1h 2m 3s"`), `format_days_human` (day/hour/minute/second
  suffixes matching `parse_human`), `format_compact` (`M:SS` under one hour,
  `H:MM:SS` at or above), `parse_compact` (accepts `M:SS`/`MM:SS` and `H:MM:SS`,
  `InvalidDuration` / `Overflow`), `format_iso8601` (e.g. `"PT0S"`, `"PT1M5S"`,
  `"P2DT3H5S"`), `is_multiple_of`, and `parse_human` (`InvalidDuration` / `Overflow`).
- **Tokens** splits literal spaces via `words`, dropping empty runs. Quotes and
  tabs are ordinary characters. `arg` returns an empty string for missing
  arguments. `command` checks the raw UTF-8 byte budget before splitting and
  excludes the command name from the argument limit (`TooLong`,
  `TooManyArguments`, `EmptyCommand`). Sanitize platform input before calling.
  `lines`, `non_empty_lines`, `line_count`, and `non_empty_line_count` handle
  and count CR, LF, and CRLF lines; `is_blank` and `first_word` (`Empty`)
  inspect whitespace-delimited text alongside `word_count`, `last_word`
  (`Empty`), and `normalize_whitespace`; `join_words`, `format_command`,
  `arg_count`, `has_arg`, and `with_arg` format, inspect, or extend tokenized commands.
- **Summary** collects unsigned samples into a nonempty `Stats` (`count`,
  `total`, `low`, `high`). Use `collect` for a `List(U64)` (`Empty` / `Overflow`),
  `one`, `push`, and `combine` for incremental or partitioned input, `mean`
  for rounded averages, `mean_floor` (`ZeroDenominator`) for floor integer
  averages, and `span`, `midpoint`, `is_single`, `is_uniform`, `contains`,
  and `overlaps` for range queries. Count and sum overflow return errors.
- **Clamp** provides overflow-safe unsigned closed-interval clamping, intersection, and basis-point scaling.
- **ByteSize** provides overflow-safe unsigned byte-size arithmetic, IEC/SI unit conversions, quotas, and alignment.
- **Slug** provides platform-neutral ASCII URL, file, and identifier slug normalization and validation.
- **Percent** provides fixed-point percentage arithmetic in basis points (`0..10_000`, representing `0.00%` to `100.00%`).
- **Interval** provides platform-neutral, overflow-safe half-open unsigned interval primitives.
- **Quota** provides deterministic resource quota and warning/critical threshold tracking.
- **RangeWindow** provides deterministic half-open integer range primitives.
- **RateScale** provides deterministic integer throughput and basis-point scaling helpers.
- **WindowStep** provides deterministic tumbling and sliding window bucketing over monotonic ticks.
- **RingIndex** provides deterministic circular-buffer ring-index arithmetic.
- **Align** provides deterministic memory, chunk, and buffer alignment arithmetic.
- **HistogramBucket** provides deterministic linear histogram bucket index and range arithmetic.
- **Stride** provides deterministic 2D row-major grid and stride arithmetic.
- **AspectRatio** provides deterministic integer aspect-ratio scaling and viewport fitting.
- **BitMask** provides deterministic 64-bit capability and feature flag mask arithmetic.
- **GridCoord** provides deterministic 2D bounded grid coordinate and row-major index math.
- **ByteRange** provides deterministic half-open byte-range arithmetic.
- **ChunkPlan** provides deterministic fixed-size chunking counts, half-open `[start, end)` chunk bounds, and offset-to-chunk lookups.
- **FixedPoint** provides deterministic unsigned `scaled / scale` fixed-point arithmetic without floating-point drift.
- **SpanWindow** provides deterministic half-open `[start, end)` unsigned span overlap, intersection, and clamping arithmetic.

Run `roc test tests/package.roc` from this directory for the external consumer. `tests/package.roc` currently exports only `[Consumer]` (66 `expect` assertions); `tests/RangeChunk0400z.roc` (4 `expect` assertions covering `ByteRange` empty/degenerate spans, `clamp_to_total`, `split_at`, and `ChunkPlan` bounds, offset lookup, and completion) is present in `tests/` but is not currently wired into `tests/package.roc`.

`Duration.parse_compact` accepts the output of `format_compact`: below
an hour use one or two minute digits and exactly two second digits, and
otherwise use the usual `H:MM:SS` form. Minutes and seconds are 0–59.
The existing `Duration.parse` still requires three fields.
