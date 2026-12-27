# Daily civil recurrence

`import cal.Daily`, where `cal` points at this package manifest.
Build a `Daily.Rule` with a civil start date, interval in days, one
ending (`Daily.Ending.Unlimited`, `Count(n)` or `Until(date)`), and
a list of excluded dates.

`Daily.preview(rule, from, through, limit)` uses an **inclusive** window.
COUNT starts at DTSTART and includes skipped instances and those prior to
the requested window. The preview returns at most 366 distinct dates;
`truncated` is true only when another non-excluded occurrence fits.
The date range is 0001–9999, with at most 366 excluded dates. Invalid
inputs are typed errors, not silently repaired.

This is civil daily recurrence only. It does not implement timezones,
alarms, parsing, or yearly rules. The existing weekly/monthly
`Recurrence.preview` API keeps its separate exclusive-start semantics.
