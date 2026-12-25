## Pure monotonic circuit-breaker state machine portable across CLI, desktop, web, Android, and cloud hosts.
CircuitBreaker := {}.{
    Config := {
        failure_threshold : U64,
        success_threshold : U64,
        cooldown_ms : U64,
        half_open_max_probes : U64,
    }.{}

    State := {
        config : Config,
        phase : [Closed, Open, HalfOpen],
        consecutive_failures : U64,
        consecutive_successes : U64,
        opened_at_ms : U64,
        in_flight_probes : U64,
    }.{}

    AllowDecision := {
        allowed : Bool,
        state : State,
        retry_after_ms : U64,
    }.{}

    u64_max : U64
    u64_max = 18446744073709551615

    ## Initialize a closed circuit breaker, rejecting zero thresholds, cooldown, or probe cap.
    init : Config -> Try(State, [InvalidConfig])
    init = |config| {
        if config.failure_threshold == 0
            or config.success_threshold == 0
            or config.cooldown_ms == 0
            or config.half_open_max_probes == 0
        {
            Err(InvalidConfig)
        } else {
            Ok({
                config,
                phase: Closed,
                consecutive_failures: 0,
                consecutive_successes: 0,
                opened_at_ms: 0,
                in_flight_probes: 0,
            })
        }
    }

    ## Current breaker phase (`Closed`, `Open`, or `HalfOpen`).
    phase : State -> [Closed, Open, HalfOpen]
    phase = |state| state.phase

    ## True when the circuit is currently `Closed`.
    is_closed : State -> Bool
    is_closed = |state| state.phase == Closed

    ## True when the circuit is currently `Open`.
    is_open : State -> Bool
    is_open = |state| state.phase == Open

    ## True when the circuit is currently `HalfOpen`.
    is_half_open : State -> Bool
    is_half_open = |state| state.phase == HalfOpen

    ## Remaining open cooldown in milliseconds at monotonic timestamp `now_ms`.
    ## Returns `0` when not `Open` or when the cooldown has elapsed.
    cooldown_remaining_ms : State, U64 -> U64
    cooldown_remaining_ms = |state, now_ms| {
        match state.phase {
            Open => {
                if now_ms <= state.opened_at_ms {
                    state.config.cooldown_ms
                } else {
                    elapsed = now_ms - state.opened_at_ms
                    if elapsed >= state.config.cooldown_ms {
                        0
                    } else {
                        state.config.cooldown_ms - elapsed
                    }
                }
            }
            _ => 0
        }
    }

    ## Decide whether a call may proceed at monotonic timestamp `now_ms`.
    ## Automatically transitions `Open` -> `HalfOpen` once the cooldown elapses.
    allow : State, U64 -> AllowDecision
    allow = |state, now_ms| {
        match state.phase {
            Closed => {
                allowed: Bool.True,
                state,
                retry_after_ms: 0,
            }
            Open => {
                rem = cooldown_remaining_ms(state, now_ms)
                if rem == 0 {
                    next_state = {
                        config: state.config,
                        phase: HalfOpen,
                        consecutive_failures: 0,
                        consecutive_successes: 0,
                        opened_at_ms: state.opened_at_ms,
                        in_flight_probes: 1,
                    }
                    {
                        allowed: Bool.True,
                        state: next_state,
                        retry_after_ms: 0,
                    }
                } else {
                    {
                        allowed: Bool.False,
                        state,
                        retry_after_ms: rem,
                    }
                }
            }
            HalfOpen => {
                if state.in_flight_probes < state.config.half_open_max_probes {
                    next_state = {
                        config: state.config,
                        phase: HalfOpen,
                        consecutive_failures: state.consecutive_failures,
                        consecutive_successes: state.consecutive_successes,
                        opened_at_ms: state.opened_at_ms,
                        in_flight_probes: sat_inc(state.in_flight_probes),
                    }
                    {
                        allowed: Bool.True,
                        state: next_state,
                        retry_after_ms: 0,
                    }
                } else {
                    {
                        allowed: Bool.False,
                        state,
                        retry_after_ms: 0,
                    }
                }
            }
        }
    }

    ## Record a successful call completion.
    ## Closes the breaker once `HalfOpen` reaches `success_threshold`.
    record_success : State -> State
    record_success = |state| {
        match state.phase {
            Closed => {
                config: state.config,
                phase: Closed,
                consecutive_failures: 0,
                consecutive_successes: 0,
                opened_at_ms: state.opened_at_ms,
                in_flight_probes: 0,
            }
            Open => state
            HalfOpen => {
                next_probes = if state.in_flight_probes > 0 { state.in_flight_probes - 1 } else { 0 }
                next_successes = sat_inc(state.consecutive_successes)
                if next_successes >= state.config.success_threshold {
                    {
                        config: state.config,
                        phase: Closed,
                        consecutive_failures: 0,
                        consecutive_successes: 0,
                        opened_at_ms: state.opened_at_ms,
                        in_flight_probes: 0,
                    }
                } else {
                    {
                        config: state.config,
                        phase: HalfOpen,
                        consecutive_failures: 0,
                        consecutive_successes: next_successes,
                        opened_at_ms: state.opened_at_ms,
                        in_flight_probes: next_probes,
                    }
                }
            }
        }
    }

    ## Record a failed call completion at monotonic timestamp `now_ms`.
    ## Opens the breaker when `Closed` reaches `failure_threshold`, or immediately from `HalfOpen`.
    record_failure : State, U64 -> State
    record_failure = |state, now_ms| {
        match state.phase {
            Closed => {
                next_failures = sat_inc(state.consecutive_failures)
                if next_failures >= state.config.failure_threshold {
                    {
                        config: state.config,
                        phase: Open,
                        consecutive_failures: next_failures,
                        consecutive_successes: 0,
                        opened_at_ms: now_ms,
                        in_flight_probes: 0,
                    }
                } else {
                    {
                        config: state.config,
                        phase: Closed,
                        consecutive_failures: next_failures,
                        consecutive_successes: 0,
                        opened_at_ms: state.opened_at_ms,
                        in_flight_probes: 0,
                    }
                }
            }
            Open => {
                next_opened = if now_ms > state.opened_at_ms { now_ms } else { state.opened_at_ms }
                {
                    config: state.config,
                    phase: Open,
                    consecutive_failures: sat_inc(state.consecutive_failures),
                    consecutive_successes: 0,
                    opened_at_ms: next_opened,
                    in_flight_probes: 0,
                }
            }
            HalfOpen => {
                {
                    config: state.config,
                    phase: Open,
                    consecutive_failures: state.config.failure_threshold,
                    consecutive_successes: 0,
                    opened_at_ms: now_ms,
                    in_flight_probes: 0,
                }
            }
        }
    }

    ## Manually trip the breaker into `Open` at `now_ms`.
    force_open : State, U64 -> State
    force_open = |state, now_ms| {
        {
            config: state.config,
            phase: Open,
            consecutive_failures: state.config.failure_threshold,
            consecutive_successes: 0,
            opened_at_ms: now_ms,
            in_flight_probes: 0,
        }
    }

    ## Manually reset the breaker back to `Closed` with zeroed counters.
    reset : State -> State
    reset = |state| {
        {
            config: state.config,
            phase: Closed,
            consecutive_failures: 0,
            consecutive_successes: 0,
            opened_at_ms: 0,
            in_flight_probes: 0,
        }
    }

    sat_inc : U64 -> U64
    sat_inc = |n| if n == u64_max { u64_max } else { n + 1 }
}

expect CircuitBreaker.init({
    failure_threshold: 0,
    success_threshold: 2,
    cooldown_ms: 5000,
    half_open_max_probes: 1,
}) == Err(InvalidConfig)

expect {
    cfg = {
        failure_threshold: 2,
        success_threshold: 2,
        cooldown_ms: 1000,
        half_open_max_probes: 1,
    }
    match CircuitBreaker.init(cfg) {
        Err(_) => Bool.False
        Ok(s0) => {
            s1 = CircuitBreaker.record_failure(s0, 100)
            s2 = CircuitBreaker.record_failure(s1, 200)
            d_blocked = CircuitBreaker.allow(s2, 500)
            d_probe1 = CircuitBreaker.allow(s2, 1200)
            d_probe2 = CircuitBreaker.allow(d_probe1.state, 1205)
            s3 = CircuitBreaker.record_success(d_probe1.state)
            d_probe3 = CircuitBreaker.allow(s3, 1210)
            s4 = CircuitBreaker.record_success(d_probe3.state)
            CircuitBreaker.is_closed(s1)
                and CircuitBreaker.is_open(s2)
                and !d_blocked.allowed
                and d_blocked.retry_after_ms == 700
                and d_probe1.allowed
                and CircuitBreaker.is_half_open(d_probe1.state)
                and !d_probe2.allowed
                and CircuitBreaker.is_half_open(s3)
                and d_probe3.allowed
                and CircuitBreaker.is_closed(s4)
        }
    }
}

expect {
    cfg = {
        failure_threshold: 1,
        success_threshold: 1,
        cooldown_ms: 500,
        half_open_max_probes: 1,
    }
    match CircuitBreaker.init(cfg) {
        Err(_) => Bool.False
        Ok(s0) => {
            s_open = CircuitBreaker.record_failure(s0, 1000)
            d_half = CircuitBreaker.allow(s_open, 1500)
            s_reopen = CircuitBreaker.record_failure(d_half.state, 1550)
            s_reset = CircuitBreaker.reset(s_reopen)
            CircuitBreaker.is_open(s_reopen)
                and CircuitBreaker.cooldown_remaining_ms(s_reopen, 1500) == 500
                and CircuitBreaker.cooldown_remaining_ms(s_reopen, 1750) == 300
                and CircuitBreaker.is_closed(s_reset)
        }
    }
}
