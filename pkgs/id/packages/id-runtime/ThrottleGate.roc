## Pure deterministic leading-edge throttle gate portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Enforces a minimum spacing interval between executions while guarding monotonically against backward clock jumps.
ThrottleGate := {}.{
    Config : {
        interval_ms : U64,
    }

    State : {
        has_fired : Bool,
        last_fired_ms : U64,
    }

    Decision : {
        allowed : Bool,
        state : State,
    }

    ## Create a throttle configuration with `interval_ms > 0`.
    init : U64 -> Try(Config, [InvalidInterval])
    init = |interval_ms| {
        if interval_ms == 0 {
            Err(InvalidInterval)
        } else {
            Ok({
                interval_ms: interval_ms,
            })
        }
    }

    ## Initial state that allows the first event immediately.
    ready : State
    ready = {
        has_fired: Bool.False,
        last_fired_ms: 0,
    }

    ## Clear throttle history so the next event fires immediately.
    reset : State -> State
    reset = |_state| ready

    ## Remaining milliseconds before the next event will be allowed (`0` when ready).
    remaining_ms : Config, State, U64 -> U64
    remaining_ms = |cfg, state, now_ms| {
        if state.has_fired {
            if now_ms < state.last_fired_ms {
                cfg.interval_ms
            } else {
                elapsed = now_ms - state.last_fired_ms
                if elapsed >= cfg.interval_ms {
                    0
                } else {
                    cfg.interval_ms - elapsed
                }
            }
        } else {
            0
        }
    }

    ## True when an event at `now_ms` is permitted to fire.
    can_fire : Config, State, U64 -> Bool
    can_fire = |cfg, state, now_ms| remaining_ms(cfg, state, now_ms) == 0

    ## Attempt to fire at `now_ms`, advancing `last_fired_ms` only when allowed.
    try_fire : Config, State, U64 -> Decision
    try_fire = |cfg, state, now_ms| {
        if can_fire(cfg, state, now_ms) {
            {
                allowed: Bool.True,
                state: {
                    has_fired: Bool.True,
                    last_fired_ms: now_ms,
                },
            }
        } else {
            {
                allowed: Bool.False,
                state: state,
            }
        }
    }
}

expect ThrottleGate.init(0) == Err(InvalidInterval)
expect {
    match ThrottleGate.init(250) {
        Ok(cfg) => {
            d1 = ThrottleGate.try_fire(cfg, ThrottleGate.ready, 1000)
            d2 = ThrottleGate.try_fire(cfg, d1.state, 1100)
            d3 = ThrottleGate.try_fire(cfg, d2.state, 900) # backward clock jump stays throttled
            d4 = ThrottleGate.try_fire(cfg, d3.state, 1250)
            d5 = ThrottleGate.try_fire(cfg, ThrottleGate.reset(d4.state), 1251)
            d1.allowed == Bool.True
                and d2.allowed == Bool.False
                and ThrottleGate.remaining_ms(cfg, d1.state, 1100) == 150
                and d3.allowed == Bool.False
                and ThrottleGate.remaining_ms(cfg, d1.state, 900) == 250
                and d4.allowed == Bool.True
                and d4.state.last_fired_ms == 1250
                and d5.allowed == Bool.True
        }
        Err(_) => Bool.False
    }
}
