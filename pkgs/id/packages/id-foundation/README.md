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

- **Decimal** stores unsigned fixed-point amounts in a U64. Choose 0–19 places.
  Inputs are 1–64 UTF-8 bytes of ASCII digits with an optional point and digits
  on both sides. Extra places, including trailing zeros, fail with `Precision`.
  Formatting always writes the requested places. Use id-portions for its
  narrower six-digit input policy and sentinel contract.
- **Ratio** compares two fractions exactly by Euclidean division, even where a
  cross product would overflow. `reduce` returns coprime terms and `nearest`
  rounds ties upward. A zero denominator returns an error.
- **Duration** uses whole seconds. `parts` decomposes elapsed seconds into
  `{ hours, minutes, seconds }`, and `from_hms` validates minutes and seconds in
  0–59 with overflow checking (`InvalidDuration` / `Overflow`). `parse` requires
  unsigned hours and two digits each for minutes and seconds in 00–59, up to 26
  total bytes. Hours can exceed 23.
- **Tokens** splits literal spaces via `words`, dropping empty runs. Quotes and
  tabs are ordinary characters. `arg` returns an empty string for missing
  arguments. `command` checks the raw UTF-8 byte budget before splitting and
  excludes the command name from the argument limit (`TooLong`,
  `TooManyArguments`, `EmptyCommand`). Sanitize platform input before calling.
  `lines` handles CR, LF and CRLF.
- **Summary** collects unsigned samples into a nonempty `Stats` (`count`,
  `total`, `low`, `high`). Use `collect` for a `List(U64)` (`Empty` / `Overflow`),
  `one` and `combine` for incremental or partitioned input, and `mean` for
  rounded averages. Count and sum overflow return errors.

Run `roc test tests/package.roc` from this directory for the external consumer.

`Duration.parse_compact` accepts the output of `format_compact`: below
an hour use one or two minute digits and exactly two second digits, and
otherwise use the usual `H:MM:SS` form. Minutes and seconds are 0–59.
The existing `Duration.parse` still requires three fields.
