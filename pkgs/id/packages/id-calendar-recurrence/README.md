# id-calendar-recurrence

Pure civil-date calculation, local event data, and a pinned current-rule timezone subset. No clocks, alarms, persistence, or network access are provided by the package.

| Module                   | Contract                                                                                                                                                                                |
| ------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Recurrence`             | Validate civil dates and preview weekly or monthly occurrences.                                                                                                                         |
| `Daily`                  | Preview bounded daily intervals, COUNT/UNTIL, and exclusions. See [Daily](DAILY.md) for inclusive window semantics.                                                                     |
| `Weekly`                 | Preview selected weekdays in Monday-based interval weeks. See [Weekly and monthly intervals](INTERVALS.md).                                                                             |
| `Monthly`                | Preview intervals anchored to the start day, with explicit short-month handling; select weekday positions in a single civil month. See [Weekly and monthly intervals](INTERVALS.md).    |
| `Yearly`                 | Preview civil yearly intervals with explicit leap-day handling. See [Yearly](YEARLY.md).                                                                                                |
| `DateSet`                | Combine materialized civil dates and additions, deduplicate, and apply exclusions. No recurrence or iCalendar parsing is implied.                                                       |
| `CivilDay`               | Convert civil-day indexes, shift days or months, and build week/month display grids across Gregorian years 1–9999.                                                                      |
| `Ordinal` _(unexported)_ | Present on disk (`Ordinal.roc`) for checked zero-based civil-day ordinals (`0001-01-01`..=`9999-12-31`), year-start ordinals, and bounds validation; not yet exported in `package.roc`. |
| `Journal`                | Replay typed edits into event state.                                                                                                                                                    |
| `Agenda`                 | Derive dated entries from journal state over a caller-specified window.                                                                                                                 |
| `AgendaText`             | Format agenda results as text.                                                                                                                                                          |
| `EditText`               | Parse text commands into typed journal edits.                                                                                                                                           |
| `Anniversary`            | Calculate civil anniversaries.                                                                                                                                                          |
| `Icalendar`              | Export and parse the supported all-day iCalendar profile; export VTODO tasks. Exports use caller-supplied timestamps and IDs.                                                           |
| `Merge`                  | Reconcile three snapshots of a single event.                                                                                                                                            |
| `BatchMerge`             | Reconcile three bounded event snapshots by ID.                                                                                                                                          |
| `Portable`               | Export and restore supported single-day, nonrecurring iCalendar events, not their edit history.                                                                                         |
| `ImportPreview`          | Inspect proposed imports without applying them.                                                                                                                                         |
| `ImportAccept`           | Return updated state with explicitly selected portable additions; perform no write.                                                                                                     |

The [manifest](package.roc) declares no package dependencies; this code performs no host effects.

`PinnedZone` is the common implementation used by Calendar Personal and
Calendar Shared. Its rules are derived from the existing 2025b current-rule
subset, not the full IANA historical database. The exact-minute annotation
parser returns local and UTC minute indexes measured from 0000-03-01, not
Unix timestamps or `CivilDay` indexes. Use `parse_ixdtf_instant` for checked
input; the low-level conversions preserve the personal calendar's existing
RFC 5545 interpretation of spring gaps, first repeated-hour occurrences and
its legacy UTC fallback. Unknown zones and pre-rule named inputs are refused
by the checked parser. The shared calendar stores UTC instants, while personal
stores wall-clock minutes and refuses an unrepresentable second fold.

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

## Core recurrence, anniversary, and journal helpers

The package also exports the following top-level entry points across its core
modules (see `DAILY.md`, `YEARLY.md`, and `INTERVALS.md` for `Daily`, `Monthly`,
and `Yearly` interval helpers):

- `Ordinal` _(internal on disk, not yet exported in `package.roc`)_ defines `Ordinal.date_at(index)` (`Recurrence.Date`, for a validated ordinal), `Ordinal.max_index` (`9999-12-31`),
  `Ordinal.is_valid_index(index)` (`Bool`), `Ordinal.checked_date_at(index)`
  (`Try(Recurrence.Date, [Outside])`), `Ordinal.from_date(date)`
  (`Try(U64, [InvalidDate])`), and `Ordinal.year_start(year)`
  (`Try(U64, [InvalidYear])`, January 1 ordinal for years `1..=9999`).
- Interval window queries: `Daily.first_in_window(rule, from, through)`
  (`Try(FirstMatch, Failure)`), `Daily.count_in_window(rule, from, through, limit)`
  (`Try(U64, Failure)` for `limit` in `1..=366`), and `next_on_or_after(rule, from, through)`
  (`Try(Next, Failure)`) on `Weekly`, `Monthly`, and `Yearly`.
- `Recurrence.is_valid_date(date)` (`Bool`) validates a civil date without
  selecting a recurrence rule; `Recurrence.occurs_on(date, rule)` (`Bool`)
  reports whether a valid civil date itself matches `rule`; and
  `Recurrence.next_weekly(after, weekdays)` (`Try(Date, WeeklyFailure)`)
  returns the first selected weekday strictly after `after`.
- `Anniversary.is_valid_rule(rule)` (`Bool`) validates a month/day pair
  (including Feb 29); `Anniversary.on_year(year, rule)`
  (`Try(Recurrence.Date, Failure)`) returns the observed civil date in year
  `1..=9999` (returning `Err(NoLaterDate)` for `LeapDayOnly` on a non-leap
  year); `Anniversary.occurs_on(today, rule)` (`Try(Bool, Failure)`) reports
  whether `today` is an observed occurrence; and
  `Anniversary.days_until(today, rule)` (`Try(U64, Failure)`) returns the
  non-negative civil-day countdown until the next occurrence.
- `Journal.empty` (`State`) is the initial empty journal state, and
  `Journal.replay(edits)` (`Try(State, ReplayFailure)`) rebuilds state from
  sequence zero, returning the first refusal at its one-based edit position
  rather than skipping it or applying the tail.
- `Agenda.between(state, after, through, limit)` (`Try(Page, Failure)`)
  projects up to `limit` (`1..=366`) journal occurrences in the `[after,
through]` window, and `AgendaText.render(page)` (`Str`) formats an
  `Agenda.Page` as stable plain text.
- `Icalendar.export_tasks(stamp, tasks)` (`Try(Str, TaskFailure)`) emits an
  RFC 5545 snapshot of visible, reconciled tasks using the caller-supplied
  UTC export stamp without inferring completion dates.
- `Merge.reconcile(base, left, right)` (`Try(Snapshot, Conflict)`) performs
  pure three-way reconciliation for a single event ID, and
  `BatchMerge.reconcile(base, left, right)`
  (`Try(List(Journal.Event), Failure)`) reconciles bounded snapshots (at most
  128 events each) in lexical UTF-8 ID order.
- `ImportAccept.accept(current, wire, selected)` (`Try(Applied, Failure)`)
  accepts explicitly selected portable calendar additions against a fresh
  wire preview without mutating `current`.

## Package export boundary and test entry list

- **Exposed package modules (`package.roc`)**: `package [Recurrence, Daily, Yearly, Monthly, Weekly, Journal, Agenda, AgendaText, EditText, Anniversary, Icalendar, Merge, BatchMerge, Portable, ImportPreview, ImportAccept, DateSet, CivilDay] {}` (`Ordinal.roc` remains unexported on disk).
- [Consumer tests](tests/package.roc) include `CivilDayBoundary1820z`, `DateSet2320z` and `Ordinal0808z`. The latter checks Gregorian cycles through `CivilDay` and `Recurrence`. Direct checks of private ordinal helpers live in `Ordinal.roc`.

`Monthly.weekday_positions` selects one-based positive and negative-from-end positions in the chronologically ordered weekday set for a single civil month. It deduplicates overlapping selections, skips positions outside the candidate set, and rejects zero or absolute positions above 366, empty weekdays/positions and invalid months. This is a pure BYSETPOS building block, not complete RRULE parsing, COUNT/UNTIL, time-zone, import/export or calendar-app support.

`OccurrenceOverride.apply` takes one bounded, already materialized, exclusion-resolved series and explicit single-instance replacements or cancellations. Moving an instance retains its original recurrence ID even if its new start coincides with another occurrence. Unknown or duplicate identities and invalid ranges fail without returning a partial result. It does not itself parse RECURRENCE-ID, expand RRULE/RDATE/EXDATE, implement THISANDFUTURE, or persist exception records.

### Finite UTC-minute series

`FixedSeries` projects a checked, finite UTC minute-index series (1–366 occurrences, 1–366 day interval, duration up to 14 days) into full overlapping occurrences of a half-open window. DTSTART counts; original start is the stable instance ID; callers can apply `OccurrenceOverride` to the full base before projection. No civil timezone or CRDT persistence is implied by this helper; native shared-calendar series register integration remains tracked in #36924.

For finite fixed UTC series, `FixedSeries.window_with_changes` composes
authorized detached changes against the complete bounded original series
before selecting half-open window overlaps. Moved-in and moved-out entries
therefore behave correctly; start-time collisions preserve original IDs.
Replacement durations use the same 1–20160 minute bound as the base.
Unknown and duplicate identities, invalid windows and invalid changes
are explicit failures, not dropped exceptions. Binding a change to a
specific CRDT time-head, permissions, and rebasing remain caller concerns.

### Finite pinned wall-minute series

`WallSeries.occurrences` and `WallSeries.window` use the pinned 2025b current-rule subset with an explicit version and named zone. A valid finite interval rule includes explicit DTSTART, skips generated nonexistent minutes before COUNT, selects the first fold, and emits stable UTC starts/identities. Unknown rules, pre-rule or out-of-range minutes and exhausted bounded candidate searches fail without partial results. This is not a complete RFC recurrence parser or historical IANA TZDB. The bounded profile includes Australia/Lord_Howe from 2008: 30-minute spring gaps and autumn folds are covered by fixed vectors using the pinned [IANA 2025b Australasia rules](https://data.iana.org/time-zones/tzdb-2025b/australasia).

`WallSeries.date_set(rule, rdates, exdates)` composes explicit local minute
lists in the rule's **same pinned zone**, including multi-value additions
and removals. Explicit gap minutes use the pre-transition offset, and fold
minutes choose the first occurrence. Generated gap minutes remain skipped.
The sorted UTC union is deduplicated before EXDATE subtraction (including
DTSTART), bounded to 366 distinct identities with at most 366 inputs per
list. Invalid/pre-profile local minutes fail the entire operation. The
result provides original identities for `OccurrenceOverride.apply`.
This is a pure minute-profile composition, not imported iCalendar syntax,
mixed-TZID dates, PERIOD RDATE, app persistence or complete TZDB support.
