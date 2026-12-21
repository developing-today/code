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
}

valid : Cooldown.State -> Bool
valid = |state| {
    state.capacity >= 1 and state.capacity <= 64 and state.delay >= 1 and state.delay <= 1000000
        and state.ready <= state.capacity and
        (if state.ready == state.capacity { state.remaining == 0 }
         else { state.remaining > 0 and state.remaining <= state.delay })
}
