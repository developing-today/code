## Pure deterministic fixed-window circuit health evaluator portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks bounded sample counts, minimum warmup samples, and failure threshold without wall-clock or timer coupling.
CircuitWindow := {}.{
    Health : [Warming, Healthy, Tripped]

    State : {
        window_size : U64,
        min_samples : U64,
        failure_threshold : U64,
        successes : U64,
        failures : U64,
    }

    ## Create an empty health window with `0 < min_samples <= window_size` and `0 < failure_threshold <= window_size`.
    init : U64, U64, U64 -> Try(State, [InvalidConfig])
    init = |window_size, min_samples, failure_threshold| {
        if window_size == 0 or min_samples == 0 or min_samples > window_size or failure_threshold == 0 or failure_threshold > window_size {
            Err(InvalidConfig)
        } else {
            Ok({
                window_size: window_size,
                min_samples: min_samples,
                failure_threshold: failure_threshold,
                successes: 0,
                failures: 0,
            })
        }
    }

    ## Total samples recorded in the current window.
    total_samples : State -> U64
    total_samples = |state| state.successes + state.failures

    ## Remaining sample slots before the current window is full.
    remaining_slots : State -> U64
    remaining_slots = |state| {
        used = total_samples(state)
        if used >= state.window_size { 0 } else { state.window_size - used }
    }

    ## Evaluate current health: `Warming` until `min_samples` are observed, `Tripped` once `failures >= failure_threshold`, else `Healthy`.
    health : State -> Health
    health = |state| {
        if total_samples(state) < state.min_samples {
            Warming
        } else if state.failures >= state.failure_threshold {
            Tripped
        } else {
            Healthy
        }
    }

    ## Record one successful call, returning `Err(WindowFull)` once `window_size` samples have been recorded.
    record_success : State -> Try(State, [WindowFull])
    record_success = |state| {
        if total_samples(state) >= state.window_size {
            Err(WindowFull)
        } else {
            Ok({
                window_size: state.window_size,
                min_samples: state.min_samples,
                failure_threshold: state.failure_threshold,
                successes: state.successes + 1,
                failures: state.failures,
            })
        }
    }

    ## Record one failed call, returning `Err(WindowFull)` once `window_size` samples have been recorded.
    record_failure : State -> Try(State, [WindowFull])
    record_failure = |state| {
        if total_samples(state) >= state.window_size {
            Err(WindowFull)
        } else {
            Ok({
                window_size: state.window_size,
                min_samples: state.min_samples,
                failure_threshold: state.failure_threshold,
                successes: state.successes,
                failures: state.failures + 1,
            })
        }
    }

    ## Reset counters to begin a fresh health window while preserving configuration.
    reset : State -> State
    reset = |state| {
        {
            window_size: state.window_size,
            min_samples: state.min_samples,
            failure_threshold: state.failure_threshold,
            successes: 0,
            failures: 0,
        }
    }
}

expect CircuitWindow.init(0, 1, 1) == Err(InvalidConfig)
expect CircuitWindow.init(4, 5, 2) == Err(InvalidConfig)
expect CircuitWindow.init(4, 2, 0) == Err(InvalidConfig)
expect {
    match CircuitWindow.init(4, 2, 2) {
        Ok(s0) => {
            match CircuitWindow.record_success(s0) {
                Ok(s1) => {
                    match CircuitWindow.record_failure(s1) {
                        Ok(s2) => {
                            match CircuitWindow.record_failure(s2) {
                                Ok(s3) => {
                                    match CircuitWindow.record_success(s3) {
                                        Ok(s4) => {
                                            cleared = CircuitWindow.reset(s4)
                                            CircuitWindow.health(s1) == Warming
                                                and CircuitWindow.health(s2) == Healthy
                                                and CircuitWindow.health(s3) == Tripped
                                                and CircuitWindow.remaining_slots(s4) == 0
                                                and CircuitWindow.record_success(s4) == Err(WindowFull)
                                                and CircuitWindow.total_samples(cleared) == 0
                                                and CircuitWindow.health(cleared) == Warming
                                        }
                                        Err(_) => Bool.False
                                    }
                                }
                                Err(_) => Bool.False
                            }
                        }
                        Err(_) => Bool.False
                    }
                }
                Err(_) => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}
