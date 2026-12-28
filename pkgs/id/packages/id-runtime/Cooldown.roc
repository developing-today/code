## Pure deterministic action cooldown gate portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Uses explicit `now_ms` clocks so rapid taps, retries, or background triggers enforce minimum spacing without ambient wall-clock state.
Cooldown := {}.{
    State : {
        interval_ms : U64,
        last_fired_ms : U64,
        has_fired : Bool,
    }

    ## Create an unfired cooldown gate with `interval_ms > 0`.
    init : U64 -> Try(State, [InvalidInterval])
    init = |interval_ms| {
        if interval_ms == 0 {
            Err(InvalidInterval)
        } else {
            Ok({ interval_ms: interval_ms, last_fired_ms: 0, has_fired: Bool.False })
        }
    }

    ## Milliseconds remaining before the gate becomes ready (`0` when ready or never fired).
    remaining_ms : State, U64 -> U64
    remaining_ms = |state, now_ms| {
        if state.has_fired == Bool.False {
            0
        } else {
            ready_at = state.last_fired_ms + state.interval_ms
            if now_ms >= ready_at { 0 } else { ready_at - now_ms }
        }
    }

    ## True when the gate may fire at `now_ms`.
    is_ready : State, U64 -> Bool
    is_ready = |state, now_ms| remaining_ms(state, now_ms) == 0

    ## Attempt to fire at `now_ms`; returns updated state on success or `Err(CoolingDown(wait_ms))`.
    trigger : State, U64 -> Try(State, [CoolingDown(U64)])
    trigger = |state, now_ms| {
        rem = remaining_ms(state, now_ms)
        if rem > 0 {
            Err(CoolingDown(rem))
        } else {
            Ok({ interval_ms: state.interval_ms, last_fired_ms: now_ms, has_fired: Bool.True })
        }
    }

    ## Reset the gate so the next trigger fires immediately.
    reset : State -> State
    reset = |state| { interval_ms: state.interval_ms, last_fired_ms: 0, has_fired: Bool.False }

    ## Update the cooldown interval (`interval_ms > 0`), preserving last-fired state.
    with_interval : State, U64 -> Try(State, [InvalidInterval])
    with_interval = |state, interval_ms| {
        if interval_ms == 0 {
            Err(InvalidInterval)
        } else {
            Ok({ interval_ms: interval_ms, last_fired_ms: state.last_fired_ms, has_fired: state.has_fired })
        }
    }
}

expect Cooldown.init(0) == Err(InvalidInterval)
expect Cooldown.init(500) == Ok({ interval_ms: 500, last_fired_ms: 0, has_fired: Bool.False })
expect Cooldown.is_ready({ interval_ms: 500, last_fired_ms: 0, has_fired: Bool.False }, 0) == Bool.True
expect Cooldown.trigger({ interval_ms: 500, last_fired_ms: 0, has_fired: Bool.False }, 1_000) == Ok({ interval_ms: 500, last_fired_ms: 1_000, has_fired: Bool.True })
expect Cooldown.remaining_ms({ interval_ms: 500, last_fired_ms: 1_000, has_fired: Bool.True }, 1_200) == 300
expect Cooldown.trigger({ interval_ms: 500, last_fired_ms: 1_000, has_fired: Bool.True }, 1_200) == Err(CoolingDown(300))
expect Cooldown.trigger({ interval_ms: 500, last_fired_ms: 1_000, has_fired: Bool.True }, 1_500) == Ok({ interval_ms: 500, last_fired_ms: 1_500, has_fired: Bool.True })
expect Cooldown.reset({ interval_ms: 500, last_fired_ms: 1_500, has_fired: Bool.True }) == { interval_ms: 500, last_fired_ms: 0, has_fired: Bool.False }
expect Cooldown.with_interval({ interval_ms: 500, last_fired_ms: 1_000, has_fired: Bool.True }, 0) == Err(InvalidInterval)
expect Cooldown.with_interval({ interval_ms: 500, last_fired_ms: 1_000, has_fired: Bool.True }, 250) == Ok({ interval_ms: 250, last_fired_ms: 1_000, has_fired: Bool.True })
