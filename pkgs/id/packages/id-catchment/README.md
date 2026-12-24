# ID catchment arithmetic

Capture converts area in tenths of square metres, rainfall and excluded
depth in tenths of millimetres, and efficiency in basis points into
tenths of litres, floored. For 50 m², 20 mm, no exclusion, and 90%
efficiency the estimate is 900.0 L. Excluded depth at or above actual
rainfall yields zero.

For a storage estimate, give simulate a capacity, starting contents and
up to 366 daily inflow/demand pairs in one shared volume unit. Each day
receives inflow, discards overflow, serves demand, and reports the
remaining water and unmet demand. This explicit event order is a model,
not a forecast of intraday conditions. Capacity and each volume are
bounded at 10^12; invalid input produces no partial result.

This helper does not estimate potable water quality, structural load,
installation limits, or site-specific losses. It does not read a weather
feed or modify the Rainwater Harvesting Calculator.

Use minimum_capacity with a ceiling, fixed starting contents, and those
same daily inputs to find the smallest positive capacity serving every
day. It refuses scenarios that cannot meet demand within the ceiling
(e.g. shortage before the first rain) instead of recommending a tank that
still runs dry. An empty series returns the smallest tank that can hold
the starting contents, with a minimum capacity of one unit. The result
describes only that dated input series and daily event order.

## Exported API (`Catchment`)

- **Types**:
  - `Day := { inflow : U64, demand : U64 }`
  - `Balance := { stored : U64, delivered : U64, spilled : U64, unmet : U64 }`
  - `Failure := [InvalidArea, InvalidDepth, InvalidEfficiency, InvalidCapacity, InvalidVolume, TooManyDays]`
  - `SizingFailure := [Invalid(Failure), CannotMeetDemand]`
- **Functions**:
  - `capture : U64, U64, U64, U64 -> Try(U64, Failure)` — computes floored tenths of a litre from area (tenths of m²), rainfall and excluded depth (tenths of mm), and efficiency (basis points).
  - `simulate : U64, U64, List(Day) -> Try(List(Balance), Failure)` — simulates daily inflow, overflow spill, and demand delivery for up to 366 days.
  - `minimum_capacity : U64, U64, List(Day) -> Try(U64, SizingFailure)` — finds the smallest positive capacity up to the ceiling that serves every supplied day.
