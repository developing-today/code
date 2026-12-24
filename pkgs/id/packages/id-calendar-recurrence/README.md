# id-calendar-recurrence

Pure civil-date calculation and local event data. No timezone conversion, alarms, persistence, or network access are provided by the package.

| Module          | Contract                                                                                                                           |
| --------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| `Recurrence`    | Validate civil dates and preview weekly or monthly occurrences.                                                                    |
| `Daily`         | Preview bounded daily intervals, COUNT/UNTIL, and exclusions. See [Daily](DAILY.md) for inclusive window semantics.                |
| `Weekly`        | Preview selected weekdays in Monday-based interval weeks. See [Weekly and monthly intervals](INTERVALS.md).                        |
| `Monthly`       | Preview intervals anchored to the start day, with explicit short-month handling. See [Weekly and monthly intervals](INTERVALS.md). |
| `Yearly`        | Preview civil yearly intervals with explicit leap-day handling. See [Yearly](YEARLY.md).                                           |
| `DateSet`       | Combine materialized civil dates and additions, deduplicate, and apply exclusions. No recurrence or iCalendar parsing is implied.  |
| `CivilDay`      | Convert civil-day indexes, shift days or months, and build week/month display grids across Gregorian years 1–9999.                 |
| `Journal`       | Replay typed edits into event state.                                                                                               |
| `Agenda`        | Derive dated entries from journal state over a caller-specified window.                                                            |
| `AgendaText`    | Format agenda results as text.                                                                                                     |
| `EditText`      | Parse text commands into typed journal edits.                                                                                      |
| `Anniversary`   | Calculate civil anniversaries.                                                                                                     |
| `Icalendar`     | Export and parse the supported all-day iCalendar profile; export VTODO tasks. Exports use caller-supplied timestamps and IDs.      |
| `Merge`         | Reconcile three snapshots of a single event.                                                                                       |
| `BatchMerge`    | Reconcile three bounded event snapshots by ID.                                                                                     |
| `Portable`      | Export and restore supported single-day, nonrecurring iCalendar events, not their edit history.                                    |
| `ImportPreview` | Inspect proposed imports without applying them.                                                                                    |
| `ImportAccept`  | Return updated state with explicitly selected portable additions; perform no write.                                                |

The [manifest](package.roc) declares no package dependencies; this code performs no host effects.

## Consumer example

Use `cal` as the alias in your package manifest (see [test manifest](tests/package.roc)). These excerpts are from the compiled [external consumer](tests/Consumer.roc).

```roc
import cal.Recurrence
```

```roc
next : Try(Recurrence.Date, Recurrence.Failure)
next = Recurrence.next_monthly({ year: 2026, month: 4, day: 30 }, 31, Recurrence.MonthEnd.LastDay)

expect match next {
    Ok(date) => date.year == 2026 and date.month == 5 and date.day == 31
    Err(_) => Bool.False
}
```

For a portable import backed by an existing trusted journal log, use `ImportAccept.accept_edits` to get the exact confirmed additions in wire order. The host can append those edits when committing the new state. The pure helper does not persist either value or promise at-most-once behavior across concurrent host processes.

`CivilDay.from_index(index)` is the checked inverse of
`Recurrence.day_index(date)` for Gregorian years 1 through 9999,
using zero for 0001-01-01. It rejects indexes beyond 9999-12-31 with
`Err(Outside)`.
This is civil-date arithmetic, not a time zone or Unix timestamp.

`CivilDay.add_days(date, days)` moves by a signed number of whole
civil days. It rejects invalid input dates and results outside
0001-01-01 through 9999-12-31. It does not add elapsed hours or
account for time zones or daylight-saving transitions.

`CivilDay.days_between(start, finish)` returns the signed civil
difference `finish - start` or refuses an invalid date. Adding the
result back to `start` returns `finish`. This is not a measurement
of elapsed hours across time zones.

`CivilDay.shift_months(date, months, policy)` moves to the specified
civil month, preserving the day when it exists. For a missing day,
`MissingDay.Reject` refuses the request with `Err(MissingTargetDay)`;
`MissingDay.LastDay` clamps to the end of the target month (invalid inputs
return `Err(InvalidDate)` and out-of-range targets return `Err(Outside)`). It never rolls into the next month.
This one-date operation does not change recurrence rules or anchors.

`CivilDay.week_range(date, first_weekday)` returns the inclusive
seven-day civil week containing a date, starting on the selected weekday.
It refuses any week that would extend outside years 1–9999 rather than
returning a partial range. No time zone is used.

`CivilDay.month_grid(year, month, first_weekday)` returns the inclusive
date bounds and row count for the smallest whole-week display grid
containing that month. It yields four to six rows and refuses a grid
that would extend outside years 1–9999.

`CivilDay.month_cells(year, month, first_weekday)` returns those dates in
display order, seven per row. Check `in_month` to distinguish padding
days before or after the requested month. It uses the same error rules as
`month_grid`.

`CivilDay.month_position(date, first_weekday)` locates a date in its own
month's display grid. Row and column are zero-based; the column counts
from the requested first weekday. Invalid dates and incomplete boundary
grids return errors.

`CivilDay.month_cell_at(year, month, first_weekday, position)` retrieves
one zero-based grid cell without allocating the full list. Its returned
`in_month` flag distinguishes days visible from adjacent months.
Out-of-grid coordinates return `InvalidPosition`.

`CivilDay.next_day(date)` and `CivilDay.prev_day(date)` step forward or backward
by one civil day, returning `Err(InvalidDate)` for invalid inputs and
`Err(Outside)` at the `9999-12-31` and `0001-01-01` calendar boundaries.

`CivilDay.is_before(first, second)` returns `Ok(Bool.True)` when `first`
strictly precedes `second` in civil calendar order (rejecting invalid dates with
`Err(InvalidDate)`). `CivilDay.is_same_week(first, second, first_weekday)`
returns whether both dates fall in the same inclusive seven-day week anchored on
`first_weekday`, rejecting invalid dates or boundary-crossing weeks with
`Err(InvalidDate)` or `Err(Outside)`.

`CivilDay` also exports the nominal types `MissingDay` (`[Reject, LastDay]`),
`WeekRange` (`{ first : Recurrence.Date, last : Recurrence.Date }`),
`MonthGrid` (`{ first : Recurrence.Date, last : Recurrence.Date, weeks : U64 }`),
`MonthCell` (`{ date : Recurrence.Date, in_month : Bool }`), and `MonthPosition`.

## `DateSet` helpers

`DateSet` combines already-materialized civil dates in chronological, distinct
order with exclusion-wins semantics and a 366-date cap per input list:

- `DateSet.compose(generated, added, excluded)` returns
  `Try(List(Recurrence.Date), [TooManyDates, InvalidDate])`.
- `DateSet.compose_with_limit(generated, added, excluded, limit)` enforces an
  output budget without counting duplicates or excluded dates, returning
  `Err(OverDateBudget)` when the composed result exceeds `limit`.
- `DateSet.union(left, right)` and `DateSet.difference(base, excluded)`
  delegate to `compose` for chronological, distinct union and set difference
  (`Try(List(Recurrence.Date), [TooManyDates, InvalidDate])`).
- `DateSet.contains(dates, target)` checks membership after validating every
  supplied date (`Try(Bool, [InvalidDate])`).
- `DateSet.in_range(dates, start, end)` filters and orders distinct valid
  dates within the inclusive `[start, end]` civil range
  (`Try(List(Recurrence.Date), [InvalidDate, InvertedRange])`).
