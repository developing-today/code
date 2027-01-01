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
  `Sat.add`, `Sat.sub`, `Sat.mul`, `Sat.min` and `Sat.max` over U64 (#32030).

- **Decimal** stores unsigned fixed-point amounts in a U64. Choose 0–19 places.
  Inputs are 1–64 UTF-8 bytes of ASCII digits with an optional point and digits
  on both sides. Extra places, including trailing zeros, fail with `Precision`.
  Formatting always writes the requested places (or use `format_trimmed` to
  strip trailing fractional zeros), while `scale_factor`, `whole_part`,
  `fractional_part`, `from_parts` (`InvalidScale` / `Precision` / `Overflow`),
  `add_checked` (`Overflow`), `sub_checked` (`Underflow`), and `rescale`
  (`InvalidScale` / `Precision` / `Overflow`), `abs_diff`, `mul_u64_checked`
  (`Overflow`), `div_u64_checked` (`DivisionByZero`), `div_u64_exact`
  (`DivisionByZero` / `Precision`), `sum_checked` (`Overflow`), `is_zero`,
  `is_whole`, `clamp`, `add_saturating`, `sub_saturating`,
  `mul_u64_saturating`, `scale_to_common` (`InvalidScale` / `Overflow`),
  and `compare_scaled` (`InvalidScale`) manipulate scaled values. Use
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
  `scale_floor`, `scale_ceil`, `scale_nearest`, `percent_floor`,
  `percent_ceil`, `percent_nearest`, `permille_floor`, `permille_ceil`,
  `basis_points_floor`, `basis_points_ceil`, `is_unit`, `is_improper`,
  `is_less`, `is_greater`, `is_less_or_equal`, `is_greater_or_equal`,
  and `complement` (`ExceedsOne`). A zero denominator returns `ZeroDenominator`.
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
- **Clamp** provides overflow-safe unsigned closed-interval clamping, intersection, and basis-point scaling (`range`, `value`, `into`, `contains`, `span`, `overlaps`, `intersect`, `hull`, `add_sat`, `sub_sat`, `shift_up`, `shift_down`, `to_bps`, `from_bps`).
- **ByteSize** provides overflow-safe unsigned byte-size arithmetic, IEC/SI unit conversions, quotas, and alignment (`kib`, `mib`, `gib`, `kb`, `mb`, `gb`, `from_kib`, `from_mib`, `from_gib`, `from_kb`, `from_mb`, `from_gb`, `add_checked`, `add_sat`, `sub_sat`, `fits`, `remaining`, `utilization_bps`, `is_aligned`, `align_down`, `align_up`, `format_iec`, `format_si`).
- **Slug** provides platform-neutral ASCII URL, file, and identifier slug normalization and validation (`normalize`, `normalize_bounded`, `truncate`, `is_valid`, `from_parts`).
- **Percent** provides fixed-point percentage arithmetic in basis points (`0..10_000`, representing `0.00%` to `100.00%`) (`bps_max`, `from_bps`, `clamp_bps`, `from_whole`, `from_ratio`, `complement`, `of_u64`, `lerp_u64`, `whole_part`, `frac_part`, `format_whole`, `format_bps`).
- **Interval** provides platform-neutral, overflow-safe half-open unsigned interval primitives (`new`, `empty_at`, `is_empty`, `len`, `contains`, `overlaps`, `intersect`, `hull`, `clamp_value`, `shift`, `split_at`).
- **Quota** provides deterministic resource quota and warning/critical threshold tracking (`init`, `remaining`, `overage`, `is_exhausted`, `try_consume`, `release`, `usage_bps`, `threshold_state`, `format_usage`).
- **RangeWindow** provides deterministic half-open integer range primitives (`init`, `len`, `is_empty`, `contains`, `clamp`, `overlaps`, `intersect`, `union_bounds`, `shift_right`, `split_at`, `format_span`).
- **RateScale** provides deterministic integer throughput and basis-point scaling helpers (`per_second_to_per_minute`, `per_second_to_per_hour`, `events_in_window_ms`, `scale_bps`, `ratio_bps`, `meets_target`, `clamp_rate`).
- **WindowStep** provides deterministic tumbling and sliding window bucketing over monotonic ticks (`init`, `is_tumbling`, `bucket_index`, `bucket_start`, `bucket_end`, `contains_in_bucket`, `is_same_bucket`).
- **RingIndex** provides deterministic circular-buffer ring-index arithmetic (`init`, `is_empty`, `is_full`, `available`, `push_slot`, `pop_slot`, `slot_at`, `clear`).
- **Align** provides deterministic memory, chunk, and buffer alignment arithmetic (`is_aligned`, `offset_in_block`, `padding_for`, `align_down`, `align_up`, `block_count`).
- **HistogramBucket** provides deterministic linear histogram bucket index and range arithmetic (`init`, `overflow_bucket`, `bucket_for`, `is_overflow`, `bucket_start`, `bucket_end`).
- **Stride** provides deterministic 2D row-major grid and stride arithmetic (`init`, `cell_count`, `in_bounds`, `to_index`, `row_of`, `col_of`).
- **AspectRatio** provides deterministic integer aspect-ratio scaling and viewport fitting (`init`, `is_landscape`, `is_portrait`, `is_square`, `scale_to_width`, `scale_to_height`, `fit_within`).
- **BitMask** provides deterministic 64-bit capability and feature flag mask arithmetic (`empty`, `bit_weight`, `single`, `is_empty`, `has_bit`, `set`, `clear`, `toggle`, `union`, `intersect`, `difference`, `has_all`, `has_any`, `count_ones`).
- **GridCoord** provides deterministic 2D bounded grid coordinate and row-major index math (`init`, `cell_count`, `in_bounds`, `to_index`, `from_index`, `step_up`, `step_down`, `step_left`, `step_right`, `manhattan_distance`).
- **ByteRange** provides deterministic half-open byte-range arithmetic (`init`, `from_length`, `length`, `is_empty`, `contains_offset`, `overlaps`, `intersect`, `clamp_to_total`, `split_at`).
- **ChunkPlan** provides deterministic fixed-size chunking counts, half-open `[start, end)` chunk bounds, and offset-to-chunk lookups (`init`, `chunk_count`, `chunk_bounds`, `chunk_index_for_offset`, `remaining_after`, `is_complete`).
- **FixedPoint** provides deterministic unsigned `scaled / scale` fixed-point arithmetic without floating-point drift (`init`, `from_whole`, `whole_part`, `frac_part`, `add`, `sub`, `mul_int`, `div_int`, `rescale_up`).
- **SpanWindow** provides deterministic half-open `[start, end)` unsigned span overlap, intersection, and clamping arithmetic (`init`, `from_len`, `len`, `is_empty`, `contains`, `overlaps`, `intersect`, `shift_forward`, `clamp_to`).

Run `roc test tests/package.roc` from this directory. The
[consumer suite](tests/package.roc) runs `Consumer` and `RangeChunk0400z`, which checks empty byte ranges, clamping, splitting, chunk
bounds, offset lookup and completion.

`Duration.parse_compact` accepts the output of `format_compact`: below
an hour use one or two minute digits and exactly two second digits, and
otherwise use the usual `H:MM:SS` form. Minutes and seconds are 0–59.
The existing `Duration.parse` still requires three fields.

## Exported types, low-level helpers, and test suites

[`package.roc`](package.roc) exports 28 modules. Beyond the primary functions summarized above, the modules expose these public types and low-level helpers/constants:

- **Exported types**:
  - `Ratio.Fraction := { numerator : U64, denominator : U64 }`
  - `Duration.Parts := { hours : U64, minutes : U64, seconds : U64 }`
  - `Tokens.Command := { name : Str, args : List(Str) }`
  - `Summary.Stats := { count : U64, total : U64, low : U64, high : U64 }`
  - `Clamp.Bounds : { low : U64, high : U64 }`
  - `Quota.State : { used : U64, limit : U64, warn_bps : U64, crit_bps : U64 }`
  - `RangeWindow.Span : { start : U64, end : U64 }`
  - `WindowStep.Config : { origin : U64, width : U64, step : U64 }`
  - `RingIndex.State : { capacity : U64, head : U64, len : U64 }`, `RingIndex.PushResult : { state : State, slot : U64, overwritten : Bool }`, `RingIndex.PopResult : { state : State, slot : U64 }`
  - `HistogramBucket.Config : { base : U64, width : U64, bucket_count : U64 }`
  - `Stride.Grid : { rows : U64, cols : U64 }`
  - `AspectRatio.Size : { width : U64, height : U64 }`
  - `GridCoord.Grid : { cols : U64, rows : U64 }`, `GridCoord.Cell : { col : U64, row : U64 }`
  - `ByteRange.State : { start : U64, end : U64 }`
  - `ChunkPlan.State : { total_bytes : U64, chunk_size : U64 }`, `ChunkPlan.ChunkBounds : { start : U64, end : U64, len : U64 }`
  - `FixedPoint.Value : { scaled : U64, scale : U64 }`
  - `SpanWindow.Span : { start : U64, end : U64 }`
- **Low-level public constants and helpers**:
  - `Clamp.u64_max : U64`, `ByteSize.u64_max : U64`, `Interval.u64_max : U64`, `Sat.u64_max : U64`
  - `ByteSize.mul_unit : U64, U64 -> Try(U64, [Overflow])`
  - `Ascii.is_whitespace : U8 -> Bool`, `Ascii.skip_whitespace : List(U8), U64, U64 -> U64`, `Ascii.trim_end_index : List(U8), U64 -> U64`
  - `JsonString.hex_digit : U8 -> U8`
  - `BitMask.pow2_acc : U64, U64 -> U64`, `BitMask.count_acc : U64, U64 -> U64`
- **Consumer tests**: [`tests/package.roc`](tests/package.roc) mounts `foundation: "../package.roc"` and runs [`tests/Consumer.roc`](tests/Consumer.roc) (66 `expect`s) and [`tests/RangeChunk0400z.roc`](tests/RangeChunk0400z.roc) (4 `expect`s), complementing inline module `expect`s across all 28 modules.
- **Static `expect` inventory (675 total)**: `605` inline `expect`s across the 28 exported modules plus `70` consumer `expect`s (`tests/Consumer.roc`: `66`, `tests/RangeChunk0400z.roc`: `4`).

## Scheduled CI & Fleet Registry

Automated checks and scheduled runs covering `pkgs/id` packages are tracked in
the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
