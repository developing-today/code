import catchment.Catchment
Consumer := {}.{}

expect match (Catchment.capture(500, 200, 0, 9000), Catchment.capture(500, 200, 5, 9000)) {
    (Ok(9000), Ok(8775)) => Bool.True
    _ => Bool.False
}

expect match (Catchment.capture(1, 1, 0, 10_000), Catchment.capture(500, 0, 10, 9000),
    Catchment.capture(500, 100, 0, 0), Catchment.capture(100_000_000, 100_000, 0, 10_000)) {
    (Ok(0), Ok(0), Ok(0), Ok(1_000_000_000_000)) => Bool.True
    _ => Bool.False
}

expect match (Catchment.capture(0, 100, 10, 9000), Catchment.capture(500, 100_001, 10, 9000),
    Catchment.capture(500, 100, 10, 10_001)) {
    (Err(Catchment.Failure.InvalidArea), Err(Catchment.Failure.InvalidDepth),
        Err(Catchment.Failure.InvalidEfficiency)) => Bool.True
    _ => Bool.False
}

expect match Catchment.simulate(100, 40, [{ inflow: 80, demand: 30 }, { inflow: 0, demand: 90 },
    { inflow: 10, demand: 10 }]) {
    Ok(results) => List.map(results, |day| (day.stored, day.delivered, day.spilled, day.unmet)) ==
        [(70, 30, 20, 0), (0, 70, 0, 20), (0, 10, 0, 0)]
    _ => Bool.False
}

expect match (Catchment.simulate(100, 101, []), Catchment.simulate(100, 0, List.repeat({ inflow: 0, demand: 0 }, 367)),
    Catchment.simulate(100, 0, [{ inflow: 5, demand: 1 }, { inflow: 1_000_000_000_001, demand: 0 }]),
    Catchment.simulate(100, 100, [])) {
    (Err(Catchment.Failure.InvalidCapacity), Err(Catchment.Failure.TooManyDays),
        Err(Catchment.Failure.InvalidVolume), Ok([])) => Bool.True
    _ => Bool.False
}

expect {
    capacity = 17
    days : List(Catchment.Day)
    days = List.map_with_index(List.repeat(Bool.True, 366), |_, i| { inflow: i % 23, demand: i % 13 })
    match Catchment.simulate(capacity, 7, days) {
        Err(_) => Bool.False
        Ok(results) => {
            folded = List.fold_with_index(results, { stored: 7, valid: Bool.True }, |past, result, i|
                match List.get(days, i) {
                    Err(_) => { ..past, valid: Bool.False }
                    Ok(day) => { stored: result.stored, valid: past.valid and result.stored <= capacity and
                        result.delivered + result.unmet == day.demand and
                        past.stored + day.inflow == result.stored + result.spilled + result.delivered }
                })
            folded.valid and List.len(results) == 366
        }
    }
}

dry_period : List(Catchment.Day)
dry_period = [{ inflow: 80, demand: 30 }, { inflow: 0, demand: 90 }, { inflow: 10, demand: 10 }]

expect match (Catchment.minimum_capacity(200, 40, dry_period), Catchment.minimum_capacity(119, 40, dry_period)) {
    (Ok(120), Err(Catchment.SizingFailure.CannotMeetDemand)) => Bool.True
    _ => Bool.False
}

expect match (Catchment.minimum_capacity(100, 0, [{ inflow: 0, demand: 1 }, { inflow: 100, demand: 0 }]),
    Catchment.minimum_capacity(100, 0, [{ inflow: 100, demand: 0 }, { inflow: 0, demand: 1 }])) {
    (Err(Catchment.SizingFailure.CannotMeetDemand), Ok(1)) => Bool.True
    _ => Bool.False
}

expect match (Catchment.minimum_capacity(12, 0, []), Catchment.minimum_capacity(12, 9, []),
    Catchment.minimum_capacity(1_000_000_000_000, 0, [{ inflow: 1_000_000_000_000, demand: 1_000_000_000_000 }])) {
    (Ok(1), Ok(9), Ok(1_000_000_000_000)) => Bool.True
    _ => Bool.False
}

expect match (Catchment.minimum_capacity(0, 0, []),
    Catchment.minimum_capacity(1, 0, [{ inflow: 1, demand: 1_000_000_000_001 }]),
    Catchment.minimum_capacity(1, 0, List.repeat({ inflow: 0, demand: 0 }, 367))) {
    (Err(Catchment.SizingFailure.Invalid(Catchment.Failure.InvalidCapacity)),
        Err(Catchment.SizingFailure.Invalid(Catchment.Failure.InvalidVolume)),
        Err(Catchment.SizingFailure.Invalid(Catchment.Failure.TooManyDays))) => Bool.True
    _ => Bool.False
}

expect match Catchment.minimum_capacity(200, 40, dry_period) {
    Ok(capacity) => match (Catchment.simulate(capacity, 40, dry_period), Catchment.simulate(capacity - 1, 40, dry_period)) {
        (Ok(sized), Ok(smaller)) => List.all(sized, |day| day.unmet == 0) and List.any(smaller, |day| day.unmet > 0)
        _ => Bool.False
    }
    _ => Bool.False
}
