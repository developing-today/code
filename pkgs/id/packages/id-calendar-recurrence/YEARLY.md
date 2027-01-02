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

`Yearly` also exports two query helpers that share `Yearly.preview`'s
validation and `Yearly.Failure` errors:

- `Yearly.occurs_on(rule, date)` (`Rule, Recurrence.Date -> Try(Bool, Failure)`):
  returns `Ok(Bool.True)` when `date` is a non-excluded occurrence of `rule`.
- `Yearly.next_on_or_after(rule, from, through)`
  (`Rule, Recurrence.Date, Recurrence.Date -> Try(Next, Failure)`):
  returns `Ok(Next.On(date))` for the first non-excluded occurrence in the
  inclusive `[from, through]` window, or `Ok(Next.None)` when none fits
  (`Next := [On(Recurrence.Date), None]`).

`Anniversary` remains the separate annual-countdown module: alongside
`Anniversary.next(today, rule)`, it exports `Anniversary.is_valid_rule(rule)`,
`Anniversary.on_year(year, rule)` (resolving the observed date in `1..=9999`,
or `Err(Failure.NoLaterDate)` for `LeapDayOnly` in a non-leap year),
`Anniversary.occurs_on(today, rule)`, and `Anniversary.days_until(today, rule)`.

## Host ABI & Platform Contract

- **Pure zero-dependency Roc package:** [`Yearly.roc`](Yearly.roc) and [`Anniversary.roc`](Anniversary.roc) (28 inline `expect` tests) under [`package.roc`](package.roc) (18 pure modules, zero external imports); exposes no standalone Wasm or native host ABI and declares no runtime capabilities.
- **Downstream host ABIs:** Apps importing `id-calendar-recurrence` compile through one of the three living platform contracts: the 16-export [Plaza ABI v1](../../examples/roc-world/ABI.md) (`plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1`, `plaza_state_codec_version() -> 1`), the 14-export [`roc-web-wasm` ABI v1](../../examples/roc-web-wasm/ABI.md) (`web_abi_version() -> 1`), or the 3-callback native `x64musl` and `arm64musl` stdio platform ([`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)).
- **Capability governance:** Runtime capability negotiation (`wants`) for host-bound apps is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [Scripts Test Workflow](../../../../.github/workflows/scripts-test.yml) — scheduled daily at `17 7 * * *` (`07:17 UTC`) plus `workflow_dispatch`.
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (`08:41 UTC`) plus `workflow_dispatch`.
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification contract.
