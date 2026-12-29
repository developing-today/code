## Sequential charge recovery from explicit simulation ticks, not elapsed wall time.
Cooldown := {}.{
    State := { capacity : U64, delay : U64, ready : U64, remaining : U64 }.{}
    Failure := [BadState, NoCharge].{}
    ForecastFailure := [BadState, AboveCapacity].{}

    start : U64, U64 -> Try(State, Failure)
    start = |capacity, delay| {
        state : State
        state = { capacity, delay, ready: capacity, remaining: 0 }
        if valid(state) { Ok(state) } else { Err(Failure.BadState) }
    }

    spend : State -> Try(State, Failure)
    spend = |state| {
        if !valid(state) { Err(Failure.BadState) }
        else if state.ready == 0 { Err(Failure.NoCharge) }
        else {
            remaining = if state.ready == state.capacity { state.delay } else { state.remaining }
            Ok({ ..state, ready: state.ready - 1, remaining })
        }
    }

    ## No wall-clock dependency; zero means the requested charge count is already ready.
    ticks_until : State, U64 -> Try(U64, ForecastFailure)
    ticks_until = |state, count| {
        if !valid(state) { Err(ForecastFailure.BadState) }
        else if count > state.capacity { Err(ForecastFailure.AboveCapacity) }
        else if count <= state.ready { Ok(0) }
        else { Ok(state.remaining + (count - state.ready - 1) * state.delay) }
    }

    ## Work is bounded by the charge limit, even for the maximum elapsed ticks.
    advance : State, U64 -> Try(State, Failure)
    advance = |state, elapsed| {
        if !valid(state) { Err(Failure.BadState) }
        else if elapsed == 0 or state.ready == state.capacity { Ok(state) }
        else {
            result = List.fold(List.repeat(0.U8, state.capacity - state.ready),
                { state, available: elapsed }, |acc, _| {
                    current = acc.state
                    if current.ready == current.capacity or acc.available == 0 { acc }
                    else if acc.available < current.remaining {
                        { state: { ..current, remaining: current.remaining - acc.available }, available: 0 }
                    } else {
                        ready = current.ready + 1
                        remaining = if ready == current.capacity { 0 } else { current.delay }
                        { state: { ..current, ready, remaining }, available: acc.available - current.remaining }
                    }
                })
            remaining = if result.state.ready < result.state.capacity { result.state.remaining - result.available } else { 0 }
            Ok({ ..result.state, remaining })
        }
    }

    ## Return Bool.True iff the cooldown state is valid and has at least one ready charge.
    can_spend : State -> Bool
    can_spend = |state| valid(state) and state.ready > 0

    ## Return Bool.True iff the cooldown state is valid and at full capacity.
    is_full : State -> Bool
    is_full = |state| valid(state) and state.ready == state.capacity

    ## Return Bool.True iff the cooldown state is valid and has zero ready charges.
    is_empty : State -> Bool
    is_empty = |state| valid(state) and state.ready == 0

    ## Number of charges currently recharging.
    missing_charges : State -> U64
    missing_charges = |state| if state.ready <= state.capacity { state.capacity - state.ready } else { 0 }

    ## Restore a valid cooldown to full capacity with zero remaining delay.
    reset : State -> Try(State, Failure)
    reset = |state| {
        if !valid(state) { Err(Failure.BadState) }
        else { Ok({ ..state, ready: state.capacity, remaining: 0 }) }
    }

    ## Spend `count` ready charges atomically; zero is a valid no-op on a valid state.
    spend_many : State, U64 -> Try(State, Failure)
    spend_many = |state, count| {
        if !valid(state) { Err(Failure.BadState) }
        else if count == 0 { Ok(state) }
        else if count > state.ready { Err(Failure.NoCharge) }
        else {
            remaining = if state.ready == state.capacity { state.delay } else { state.remaining }
            Ok({ ..state, ready: state.ready - count, remaining })
        }
    }

    ## Total ticks remaining until all charges are recovered; zero when already full.
    ticks_until_full : State -> Try(U64, Failure)
    ticks_until_full = |state| {
        if !valid(state) { Err(Failure.BadState) }
        else if state.ready == state.capacity { Ok(0) }
        else { Ok(state.remaining + (state.capacity - state.ready - 1) * state.delay) }
    }

    ## Recharge progress of the currently recovering charge in basis points [0, 10000].
    ## Returns 10000 when already at full capacity.
    charge_progress_bps : State -> Try(U64, Failure)
    charge_progress_bps = |state| {
        if !valid(state) { Err(Failure.BadState) }
        else if state.ready == state.capacity { Ok(10000) }
        else { Ok(((state.delay - state.remaining) * 10000) / state.delay) }
    }
}

valid : Cooldown.State -> Bool
valid = |state| {
    state.capacity >= 1 and state.capacity <= 64 and state.delay >= 1 and state.delay <= 1000000
        and state.ready <= state.capacity and
        (if state.ready == state.capacity { state.remaining == 0 }
         else { state.remaining > 0 and state.remaining <= state.delay })
}

expect {
    full = Cooldown.start(2, 10) ?? crash "valid cooldown"
    s1 = Cooldown.spend(full) ?? crash "first charge"
    s2 = Cooldown.spend(s1) ?? crash "second charge"
    match (Cooldown.ticks_until(s2, 1), Cooldown.ticks_until(s2, 2)) {
        (Ok(t1), Ok(t2)) =>
            Cooldown.is_full(full)
                and Cooldown.can_spend(full)
                and !Cooldown.is_empty(full)
                and Cooldown.missing_charges(full) == 0
                and Cooldown.is_empty(s2)
                and !Cooldown.can_spend(s2)
                and Cooldown.missing_charges(s2) == 2
                and t1 == 10
                and t2 == 20
        _ => Bool.False
    }
}

expect {
    full = Cooldown.start(2, 10) ?? crash "valid cooldown"
    s1 = Cooldown.spend(full) ?? crash "first charge"
    s2 = Cooldown.spend(s1) ?? crash "second charge"
    half = Cooldown.advance(s2, 10) ?? crash "valid advance"
    refilled = Cooldown.reset(s2) ?? crash "valid reset"
    match (Cooldown.spend(s2), Cooldown.ticks_until(s2, 3)) {
        (Err(Cooldown.Failure.NoCharge), Err(Cooldown.ForecastFailure.AboveCapacity)) =>
            Cooldown.can_spend(half)
                and Cooldown.missing_charges(half) == 1
                and Cooldown.is_full(refilled)
        _ => Bool.False
    }
}

expect {
    full = Cooldown.start(3, 10) ?? crash "valid cooldown"
    noop = Cooldown.spend_many(full, 0) ?? crash "zero spend is no-op"
    spent2 = Cooldown.spend_many(full, 2) ?? crash "spend two charges"
    mid = Cooldown.advance(spent2, 5) ?? crash "halfway through one charge"
    match (
        Cooldown.ticks_until_full(full),
        Cooldown.ticks_until_full(spent2),
        Cooldown.ticks_until_full(mid),
        Cooldown.charge_progress_bps(full),
        Cooldown.charge_progress_bps(spent2),
        Cooldown.charge_progress_bps(mid),
        Cooldown.spend_many(spent2, 2),
    ) {
        (Ok(t_full), Ok(t_spent), Ok(t_mid), Ok(p_full), Ok(p_spent), Ok(p_mid), Err(Cooldown.Failure.NoCharge)) =>
            Cooldown.is_full(noop)
                and spent2.ready == 1
                and t_full == 0
                and t_spent == 20
                and t_mid == 15
                and p_full == 10000
                and p_spent == 0
                and p_mid == 5000
        _ => Bool.False
    }
}
