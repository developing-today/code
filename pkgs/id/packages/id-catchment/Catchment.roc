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
                balance = balance_day(capacity, state.stored, day)
                { stored: balance.stored, balances: List.append(state.balances, balance) }
            })
            Ok(run.balances)
        }
    }
    SizingFailure := [Invalid(Failure), CannotMeetDemand].{}

    ## Find the least positive capacity that serves every supplied day,
    ## keeping the initial contents and day ordering fixed.
    minimum_capacity : U64, U64, List(Day) -> Try(U64, SizingFailure)
    minimum_capacity = |upper, initial, days| {
        if upper == 0 or upper > 1_000_000_000_000 or initial > upper {
            Err(SizingFailure.Invalid(Failure.InvalidCapacity))
        } else if List.len(days) > 366 { Err(SizingFailure.Invalid(Failure.TooManyDays)) }
        else if List.any(days, |day| day.inflow > 1_000_000_000_000 or day.demand > 1_000_000_000_000) {
            Err(SizingFailure.Invalid(Failure.InvalidVolume))
        } else if !serves(upper, initial, days) { Err(SizingFailure.CannotMeetDemand) }
        else { Ok(search(if initial == 0 { 1 } else { initial }, upper, initial, days)) }
    }

}

balance_day : U64, U64, Catchment.Day -> Catchment.Balance
balance_day = |capacity, stored, day| {
    available = stored + day.inflow
    retained = if available > capacity { capacity } else { available }
    delivered = if day.demand > retained { retained } else { day.demand }
    { stored: retained - delivered, delivered, spilled: available - retained, unmet: day.demand - delivered }
}

serves : U64, U64, List(Catchment.Day) -> Bool
serves = |capacity, initial, days| match List.fold_until(days, Ok(initial), |progress, day| match progress {
    Err(_) => Break(Err(Short))
    Ok(stored) => {
        today = balance_day(capacity, stored, day)
        if today.unmet > 0 { Break(Err(Short)) } else { Continue(Ok(today.stored)) }
    }
}) {
    Ok(_) => Bool.True
    _ => Bool.False
}

search : U64, U64, U64, List(Catchment.Day) -> U64
search = |lower, upper, initial, days| {
    if lower == upper { lower }
    else {
        middle = lower + (upper - lower) / 2
        if serves(middle, initial, days) { search(lower, middle, initial, days) }
        else { search(middle + 1, upper, initial, days) }
    }
}
