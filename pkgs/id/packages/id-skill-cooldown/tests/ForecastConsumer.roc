import skill.Cooldown

expect {
    match Cooldown.start(3, 5) {
        Err(_) => Bool.False
        Ok(s) => Cooldown.ticks_until(s, 0) == Ok(0) and Cooldown.ticks_until(s, 3) == Ok(0)
    }
}

expect {
    state : Cooldown.State
    state = { capacity: 4, delay: 5, ready: 1, remaining: 2 }
    Cooldown.ticks_until(state, 1) == Ok(0) and Cooldown.ticks_until(state, 2) == Ok(2)
        and Cooldown.ticks_until(state, 4) == Ok(12)
        and Cooldown.ticks_until(state, 5) == Err(Cooldown.ForecastFailure.AboveCapacity)
}

expect {
    state : Cooldown.State
    state = { capacity: 64, delay: 1000000, ready: 0, remaining: 1000000 }
    Cooldown.ticks_until(state, 64) == Ok(64000000)
}

expect {
    state : Cooldown.State
    state = { capacity: 3, delay: 5, ready: 1, remaining: 2 }
    match (Cooldown.advance(state, 6), Cooldown.advance(state, 7)) {
        (Ok(before), Ok(at)) => before.ready == 2 and at.ready == 3
            and Cooldown.ticks_until(before, 3) == Ok(1) and Cooldown.ticks_until(at, 3) == Ok(0)
        _ => Bool.False
    }
}

expect {
    bad : Cooldown.State
    bad = { capacity: 2, delay: 3, ready: 1, remaining: 0 }
    Cooldown.ticks_until(bad, 0) == Err(Cooldown.ForecastFailure.BadState)
}
