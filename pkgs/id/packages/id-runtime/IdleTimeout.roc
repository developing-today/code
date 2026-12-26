## Pure deterministic session and connection idle-timeout tracker portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks last activity timestamp, monotonic clock-skew protection, optional warning lead window, and expiration state.
IdleTimeout := {}.{
    Config : {
        timeout_ms : U64,
        warn_before_ms : U64,
    }

    State : {
        last_active_ms : U64,
        active : Bool,
    }

    ## Create an idle-timeout configuration with `timeout_ms > 0` and `warn_before_ms <= timeout_ms`.
    init : U64, U64 -> Try(Config, [InvalidConfig])
    init = |timeout_ms, warn_before_ms| {
        if timeout_ms == 0 or warn_before_ms > timeout_ms {
            Err(InvalidConfig)
        } else {
            Ok({
                timeout_ms: timeout_ms,
                warn_before_ms: warn_before_ms,
            })
        }
    }

    ## Unstarted idle tracker state.
    inactive : State
    inactive = {
        last_active_ms: 0,
        active: Bool.False,
    }

    ## Begin tracking activity at `now_ms`.
    start : U64 -> State
    start = |now_ms| {
        {
            last_active_ms: now_ms,
            active: Bool.True,
        }
    }

    ## Record activity at `now_ms`, guarding monotonically against backward clock jumps.
    touch : State, U64 -> State
    touch = |state, now_ms| {
        if state.active and now_ms < state.last_active_ms {
            state
        } else {
            {
                last_active_ms: now_ms,
                active: Bool.True,
            }
        }
    }

    ## Stop tracking and clear activity state.
    reset : State -> State
    reset = |_state| inactive

    ## Elapsed idle milliseconds since `last_active_ms` (saturating at `0` when inactive or behind).
    elapsed_ms : State, U64 -> U64
    elapsed_ms = |state, now_ms| {
        if state.active and now_ms >= state.last_active_ms {
            now_ms - state.last_active_ms
        } else {
            0
        }
    }

    ## Remaining milliseconds before expiration (returns `timeout_ms` when inactive, `0` once expired).
    remaining_ms : Config, State, U64 -> U64
    remaining_ms = |cfg, state, now_ms| {
        if state.active {
            elapsed = elapsed_ms(state, now_ms)
            if elapsed >= cfg.timeout_ms {
                0
            } else {
                cfg.timeout_ms - elapsed
            }
        } else {
            cfg.timeout_ms
        }
    }

    ## True when an active session has reached or exceeded `timeout_ms`.
    is_expired : Config, State, U64 -> Bool
    is_expired = |cfg, state, now_ms| {
        state.active and elapsed_ms(state, now_ms) >= cfg.timeout_ms
    }

    ## True when an active, non-expired session is within `warn_before_ms` of expiring.
    is_warning : Config, State, U64 -> Bool
    is_warning = |cfg, state, now_ms| {
        if state.active and cfg.warn_before_ms > 0 {
            rem = remaining_ms(cfg, state, now_ms)
            rem > 0 and rem <= cfg.warn_before_ms
        } else {
            Bool.False
        }
    }
}

expect IdleTimeout.init(0, 0) == Err(InvalidConfig)
expect IdleTimeout.init(1000, 1001) == Err(InvalidConfig)
expect {
    match IdleTimeout.init(30000, 5000) {
        Ok(cfg) => {
            s0 = IdleTimeout.inactive
            s1 = IdleTimeout.start(1000)
            s2 = IdleTimeout.touch(s1, 900) # backward clock jump ignored
            s3 = IdleTimeout.touch(s2, 10000)
            s4 = IdleTimeout.reset(s3)
            IdleTimeout.is_expired(cfg, s0, 99999) == Bool.False
                and IdleTimeout.remaining_ms(cfg, s0, 99999) == 30000
                and IdleTimeout.elapsed_ms(s1, 25000) == 24000
                and IdleTimeout.is_warning(cfg, s1, 25000) == Bool.False
                and IdleTimeout.is_warning(cfg, s1, 26000) == Bool.True
                and IdleTimeout.remaining_ms(cfg, s1, 26000) == 5000
                and IdleTimeout.is_expired(cfg, s1, 30999) == Bool.False
                and IdleTimeout.is_expired(cfg, s1, 31000) == Bool.True
                and IdleTimeout.is_warning(cfg, s1, 31000) == Bool.False
                and s2.last_active_ms == 1000
                and IdleTimeout.elapsed_ms(s3, 15000) == 5000
                and s4.active == Bool.False
        }
        Err(_) => Bool.False
    }
}
