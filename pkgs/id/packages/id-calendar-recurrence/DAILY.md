# Daily civil recurrence

`import cal.Daily`, where `cal` points at this package manifest.
Build a `Daily.Rule` with a civil start date, interval in days, one
ending (`Daily.Ending.Unlimited`, `Count(n)` or `Until(date)`), and
a list of excluded dates.

`Daily.preview(rule, from, through, limit)` uses an **inclusive** window.
COUNT starts at DTSTART and includes skipped instances and those prior to
the requested window. The preview returns 1 through 366 distinct dates
(`limit` must be in `1..=366`); `truncated` is true only when another
non-excluded occurrence fits. The date range is 0001–9999, `interval`
must be in `1..=3652059`, and `excluded` may contain at most 366 valid
civil dates.

Invalid inputs return typed `Daily.Failure` errors rather than being
silently repaired:

- `InvalidInterval`: `rule.interval < 1` or `rule.interval > 3652059`
- `InvalidLimit`: `limit < 1` or `limit > 366`
- `TooManyExclusions`: `List.len(rule.excluded) > 366`
- `InvalidDate`: invalid `start`, `from`, `through`, `Until` date, or excluded date
- `ReversedWindow`: `from > through`
- `InvalidEnding`: `Ending.Count(0)` or `Ending.Until(last)` with `last < start`

Single-date and window query helpers share the same rule validation and
`Daily.Failure` errors as `Daily.preview`:

- `Daily.occurs_on(rule, date)` (`Rule, Recurrence.Date -> Try(Bool, Failure)`):
  returns `Ok(Bool.True)` when `date` is a non-excluded occurrence of `rule`,
  honoring `COUNT`, `UNTIL`, and `excluded`.
- `Daily.first_in_window(rule, from, through)`
  (`Rule, Recurrence.Date, Recurrence.Date -> Try(FirstMatch, Failure)`):
  returns `Ok(FirstMatch.Found(date))` for the first non-excluded occurrence in
  the inclusive `[from, through]` window, or `Ok(FirstMatch.NoneInWindow)` when
  none matches (`FirstMatch := [Found(Recurrence.Date), NoneInWindow]`).
- `Daily.count_in_window(rule, from, through, limit)`
  (`Rule, Recurrence.Date, Recurrence.Date, U64 -> Try(U64, Failure)`):
  counts non-excluded occurrences in `[from, through]` up to `limit` (`1..=366`).

This is civil daily recurrence only. It does not implement timezones,
alarms, parsing, or yearly rules. The existing weekly/monthly
`Recurrence.preview` API keeps its separate exclusive-start semantics.
