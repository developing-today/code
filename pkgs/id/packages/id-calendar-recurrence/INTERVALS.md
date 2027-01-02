# Weekly and monthly civil intervals

Use these pure preview modules when a series has a start date, interval,
and ending rule. The older `Recurrence.preview` API still uses an exclusive
`after` date and provides simpler weekday/month-day queries. The
`Weekly.preview` and `Monthly.preview` windows are both inclusive.

## Shared rules

- The start date is the series anchor. A narrow preview window does not
  restart `COUNT` or change interval alignment.
- `COUNT` counts occurrences before exclusions and before clipping to the
  requested window. `UNTIL` includes a matching occurrence on its date.
- Use `Unlimited` when there is neither a count nor an end date.
- The result cap (`limit`) is `1..=366` (`InvalidLimit`). `truncated`
  means another visible occurrence fits the requested window, not that
  the series continues later.
- `excluded` accepts at most 366 valid civil dates (`TooManyExclusions`
  or `InvalidDate`). `from > through` returns `ReversedWindow`.
  `Ending.Count(0)` or `Ending.Until(last)` with `last < start` returns
  `InvalidEnding` (an invalid `Until` date returns `InvalidDate`).
- Dates are civil dates. These APIs do not interpret time zones, RRULE
  text, recurrence exceptions keyed by timestamp, or app storage.

## Weekly: selected weekdays

Weeks start on Monday. `rule.interval` must be in `1..=521723`
(`InvalidInterval`), `weekdays` must be non-empty (`NoWeekdays`), and
the start date must be one of the selected weekdays (`StartNotSelected`).
`Weekly.Failure` covers `InvalidDate`, `ReversedWindow`,
`InvalidInterval`, `InvalidLimit`, `InvalidEnding`, `NoWeekdays`,
`StartNotSelected`, and `TooManyExclusions`. Duplicate weekdays do not
create duplicate occurrences. A series starting late in a week does not
emit the earlier selected dates in that first week.

This example begins Friday, January 2, 2026, and selects Monday and
Friday in every other week. January 12 is excluded but counts toward
the four-date maximum. The preview begins after January 2, so it returns
January 16 and January 26 only.

```roc
import cal.Recurrence
import cal.Weekly

WeeklyExample := {}.{}

date : U64 -> Recurrence.Date
date = |day| { year: 2026, month: 1, day }

rule : Weekly.Rule
rule = {
    start: date(2),
    interval: 2,
    weekdays: [Recurrence.Weekday.Monday, Recurrence.Weekday.Friday],
    ending: Weekly.Ending.Count(4),
    excluded: [date(12)],
}

expect match Weekly.preview(rule, date(3), date(31), 2) {
    Ok(result) => List.map(result.dates, |d| d.day) == [16, 26] and !result.truncated
    Err(_) => Bool.False
}
```

## Monthly: short months

`rule.interval` must be in `1..=119988` (`InvalidInterval`), and
`Monthly.Failure` covers `InvalidDate`, `ReversedWindow`,
`InvalidInterval`, `InvalidLimit`, `InvalidEnding`, and
`TooManyExclusions`. `SkipMonth` omits a month without the anchor day
and does not consume `COUNT`. `LastDay` substitutes that month's last
day and does consume `COUNT`. Neither policy changes the original anchor
for later months.

`Monthly` also exports two query helpers that share `Monthly.preview`'s
validation and `Monthly.Failure` errors:

- `Monthly.occurs_on(rule, date)` (`Rule, Recurrence.Date -> Try(Bool, Failure)`):
  returns `Ok(Bool.True)` when `date` is a non-excluded occurrence of `rule`.
- `Monthly.next_on_or_after(rule, from, through)`
  (`Rule, Recurrence.Date, Recurrence.Date -> Try(Next, Failure)`):
  returns `Ok(Next.On(date))` for the first non-excluded occurrence in the
  inclusive `[from, through]` window, or `Ok(Next.None)` when none fits
  (`Next := [On(Recurrence.Date), None]`).

This series begins January 31, 2026. February's substituted day is
excluded, but it consumes one of the four slots. March returns to the
31st; April substitutes the 30th.

```roc
import cal.Monthly
import cal.Recurrence

MonthlyExample := {}.{}

date : U64, U64 -> Recurrence.Date
date = |month, day| { year: 2026, month, day }

rule : Monthly.Rule
rule = {
    start: date(1, 31),
    interval: 1,
    month_end: Recurrence.MonthEnd.LastDay,
    ending: Monthly.Ending.Count(4),
    excluded: [date(2, 28)],
}

expect match Monthly.preview(rule, date(1, 31), date(5, 31), 3) {
    Ok(result) => List.map(result.dates, |d| d.month * 100 + d.day) == [131, 331, 430] and
        !result.truncated
    Err(_) => Bool.False
}
```

## Host ABI & Platform Contract

- **Pure zero-dependency Roc package:** [`Weekly.roc`](Weekly.roc) and [`Monthly.roc`](Monthly.roc) under [`package.roc`](package.roc) (18 pure modules, zero external imports); exposes no standalone Wasm or native host ABI and declares no runtime capabilities.
- **Downstream host ABIs:** Apps importing `id-calendar-recurrence` compile through one of the three living platform contracts: the 16-export [Plaza ABI v1](../../examples/roc-world/ABI.md) (`plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1`, `plaza_state_codec_version() -> 1`), the 14-export [`roc-web-wasm` ABI v1](../../examples/roc-web-wasm/ABI.md) (`web_abi_version() -> 1`), or the 3-callback native `x64musl` and `arm64musl` stdio platform ([`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)).
- **Capability governance:** Runtime capability negotiation (`wants`) for host-bound apps is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [Scripts Test Workflow](../../../../.github/workflows/scripts-test.yml) — scheduled daily at `17 7 * * *` (`07:17 UTC`) plus `workflow_dispatch`.
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (`08:41 UTC`) plus `workflow_dispatch`.
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification contract.
