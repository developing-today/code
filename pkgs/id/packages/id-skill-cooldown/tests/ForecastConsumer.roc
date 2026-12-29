import skill.Cooldown

ForecastConsumer := {}.{}

expect {
    match Cooldown.start(3, 5) {
        Err(_) => Bool.False
        Ok(s) => forecasts(s, 0, 0) and forecasts(s, 3, 0)
    }
}

expect {
    state : Cooldown.State
    state = { capacity: 4, delay: 5, ready: 1, remaining: 2 }
    forecasts(state, 1, 0) and forecasts(state, 2, 2)
        and forecasts(state, 4, 12)
        and (match Cooldown.ticks_until(state, 5) {
            Err(Cooldown.ForecastFailure.AboveCapacity) => Bool.True
            _ => Bool.False
        })
}

expect {
    state : Cooldown.State
    state = { capacity: 64, delay: 1000000, ready: 0, remaining: 1000000 }
    forecasts(state, 64, 64000000)
}

expect {
    state : Cooldown.State
    state = { capacity: 3, delay: 5, ready: 1, remaining: 2 }
    match (Cooldown.advance(state, 6), Cooldown.advance(state, 7)) {
        (Ok(before), Ok(at)) => before.ready == 2 and at.ready == 3
            and forecasts(before, 3, 1) and forecasts(at, 3, 0)
        _ => Bool.False
    }
}

expect {
    bad : Cooldown.State
    bad = { capacity: 2, delay: 3, ready: 1, remaining: 0 }
    (match Cooldown.ticks_until(bad, 0) {
            Err(Cooldown.ForecastFailure.BadState) => Bool.True
            _ => Bool.False
        })
}

forecasts : Cooldown.State, U64, U64 -> Bool
forecasts = |state, count, expected| match Cooldown.ticks_until(state, count) {
    Ok(ticks) => ticks == expected
    Err(_) => Bool.False
}
