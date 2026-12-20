## Metric capture estimates and a bounded daily tank balance.
Catchment := {}.{
    Day := { inflow : U64, demand : U64 }.{}
    Balance := { stored : U64, delivered : U64, spilled : U64, unmet : U64 }.{}
    Failure := [InvalidArea, InvalidDepth, InvalidEfficiency, InvalidCapacity, InvalidVolume, TooManyDays].{}

    ## Area in tenths of m², depths in tenths of mm, efficiency in basis
    ## points. The excluded depth is subtracted before applying efficiency.
    ## The result floors to tenths of a litre.
    capture : U64, U64, U64, U64 -> Try(U64, Failure)
    capture = |area, depth, excluded, efficiency| {
        if area == 0 or area > 100_000_000 { Err(Failure.InvalidArea) }
        else if depth > 100_000 or excluded > 100_000 { Err(Failure.InvalidDepth) }
        else if efficiency > 10_000 { Err(Failure.InvalidEfficiency) }
        else if excluded >= depth { Ok(0) }
        else { Ok(area * (depth - excluded) * efficiency / 100_000) }
    }

    ## One result per day: receive inflow, spill any excess, then consume
    ## demand. All quantities must share the same volume unit.
    simulate : U64, U64, List(Day) -> Try(List(Balance), Failure)
    simulate = |capacity, initial, days| {
        if capacity == 0 or capacity > 1_000_000_000_000 or initial > capacity { Err(Failure.InvalidCapacity) }
        else if List.len(days) > 366 { Err(Failure.TooManyDays) }
        else if List.any(days, |day| day.inflow > 1_000_000_000_000 or day.demand > 1_000_000_000_000) {
            Err(Failure.InvalidVolume)
        } else {
            run = List.fold(days, { stored: initial, balances: [] }, |state, day| {
                available = state.stored + day.inflow
                retained = if available > capacity { capacity } else { available }
                delivered = if day.demand > retained { retained } else { day.demand }
                balance : Balance
                balance = { stored: retained - delivered, delivered, spilled: available - retained, unmet: day.demand - delivered }
                { stored: balance.stored, balances: List.append(state.balances, balance) }
            })
            Ok(run.balances)
        }
    }
}
