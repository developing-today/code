# Yearly civil recurrence

`Yearly.preview(rule, from, through, limit)` expands occurrences from a
valid civil DTSTART on the same month and day at an interval of `1..=9999`
years. Build a `Yearly.Rule` with `start`, `interval`, `feb29`
(`Anniversary.Feb29Policy`), `ending` (`Yearly.Ending.Unlimited`,
`Count(U64)`, or `Until(Recurrence.Date)`), and `excluded`. The supplied
window and `UNTIL` date are inclusive. Supply a `limit` of `1..=366` dates
and at most 366 valid excluded dates. No timezone, alarms, parsing or app
wiring.

Invalid inputs return typed `Yearly.Failure` errors rather than being
silently repaired:

- `InvalidInterval`: `rule.interval < 1` or `rule.interval > 9999`
- `InvalidLimit`: `limit < 1` or `limit > 366`
- `TooManyExclusions`: `List.len(rule.excluded) > 366`
- `InvalidDate`: invalid `start`, `from`, `through`, `Until` date, or excluded date
- `ReversedWindow`: `from > through`
- `InvalidEnding`: `Ending.Count(0)` or `Ending.Until(last)` with `last < start`

For February 29, choose `Anniversary.Feb29Policy.LeapDayOnly` to skip
non-leap years, or `Feb28`/`Mar1` to use those dates. A skipped (missing)
February 29 does not consume COUNT. A valid occurrence before the
window or explicitly excluded does consume COUNT. The unmodified
DTSTART is eligible as occurrence one even if excluded. `truncated`
means more non-excluded dates fit the requested window.

`Anniversary.next` remains the separate next-date countdown API.
