# ID catchment arithmetic

`Catchment.capture` converts area in tenths of square metres (`1..=100_000_000`,
`InvalidArea`), rainfall and excluded depth in tenths of millimetres
(`0..=100_000`, `InvalidDepth`), and efficiency in basis points (`0..=10_000`,
`InvalidEfficiency`) into tenths of litres, floored. For 50 m², 20 mm, no
exclusion, and 90% efficiency the estimate is 900.0 L. Excluded depth at or
above actual rainfall yields zero.

For a storage estimate, give `Catchment.simulate` a positive capacity
(`1..=10^12`), starting contents (`<= capacity`, `InvalidCapacity`), and
up to 366 daily inflow/demand pairs (`TooManyDays`) in one shared volume unit.
Each day receives inflow, discards overflow, serves demand, and returns a
`Balance` (`stored`, `delivered`, `spilled`, `unmet`). This explicit event
order is a model, not a forecast of intraday conditions. Each daily inflow
and demand is bounded at 10^12 (`InvalidVolume`); invalid input produces no
partial result.

This helper does not estimate potable water quality, structural load,
installation limits, or site-specific losses. It does not read a weather
feed or modify the Rainwater Harvesting Calculator.

Use `Catchment.minimum_capacity` with a positive ceiling (`1..=10^12`), fixed starting contents (`<= ceiling`), and those
same daily inputs to find the smallest positive capacity serving every
day. It refuses scenarios that cannot meet demand within the ceiling
(`Catchment.SizingFailure`: `Invalid(Failure)` or `CannotMeetDemand`, e.g. shortage before the first rain) instead of recommending a tank that
(e.g. shortage before the first rain) instead of recommending a tank that
still runs dry. An empty series returns the smallest tank that can hold
the starting contents, with a minimum capacity of one unit. The result
describes only that dated input series and daily event order.

## Exported API (`Catchment`)

Use `Catchment.minimum_capacity` with a ceiling, fixed starting contents, and those
For a storage estimate, give `Catchment.simulate` a capacity, starting contents and
up to 366 daily inflow/demand pairs (`Catchment.Day`: `{ inflow, demand }`) in one shared volume unit. Each day
`Catchment` provides zero-dependency metric catchment and storage arithmetic.
`Catchment.capture(area, rainfall, excluded, efficiency)` converts area in tenths of square metres, rainfall and excluded

- **Types**:
  - `Day := { inflow : U64, demand : U64 }`
  - `Balance := { stored : U64, delivered : U64, spilled : U64, unmet : U64 }`
  - `Failure := [InvalidArea, InvalidDepth, InvalidEfficiency, InvalidCapacity, InvalidVolume, TooManyDays]`
  - `SizingFailure := [Invalid(Failure), CannotMeetDemand]`
- **Functions**:
  - `capture : U64, U64, U64, U64 -> Try(U64, Failure)` — computes floored tenths of a litre from area (tenths of m²), rainfall and excluded depth (tenths of mm), and efficiency (basis points).
  - `simulate : U64, U64, List(Day) -> Try(List(Balance), Failure)` — simulates daily inflow, overflow spill, and demand delivery for up to 366 days.
  - `minimum_capacity : U64, U64, List(Day) -> Try(U64, SizingFailure)` — finds the smallest positive capacity up to the ceiling that serves every supplied day.
    remaining water and unmet demand (`Catchment.Balance`: `{ stored, delivered, spilled, unmet }`). This explicit event order is a model,
    bounded at 10^12; invalid input returns `Catchment.Failure` (`InvalidArea`, `InvalidDepth`, `InvalidEfficiency`, `InvalidCapacity`, `InvalidVolume`, `TooManyDays`) and produces no partial result.
