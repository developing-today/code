## Pure deterministic AIMD adaptive concurrency controller portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Grows concurrency additively on healthy completions and backs off multiplicatively in basis points (`1..9_999`) on throttling.
ConcurrencyCap := {}.{
    State : {
        min_limit : U64,
        max_limit : U64,
        current_limit : U64,
        in_flight : U64,
        step_up : U64,
        backoff_bps : U64,
    }

    ## Create an AIMD controller starting at `min_limit` with `0 < min_limit <= max_limit`, `step_up > 0`, and `0 < backoff_bps < 10_000`.
    init : U64, U64, U64, U64 -> Try(State, [InvalidConfig])
    init = |min_limit, max_limit, step_up, backoff_bps| {
        if min_limit == 0 or max_limit < min_limit or step_up == 0 or backoff_bps == 0 or backoff_bps >= 10_000 {
            Err(InvalidConfig)
        } else {
            Ok({
                min_limit: min_limit,
                max_limit: max_limit,
                current_limit: min_limit,
                in_flight: 0,
                step_up: step_up,
                backoff_bps: backoff_bps,
            })
        }
    }

    ## Current adaptive concurrency ceiling.
    limit : State -> U64
    limit = |state| state.current_limit

    ## Active in-flight operations currently holding permits.
    in_flight : State -> U64
    in_flight = |state| state.in_flight

    ## Remaining permits available before saturation.
    available : State -> U64
    available = |state| {
        if state.in_flight >= state.current_limit { 0 } else { state.current_limit - state.in_flight }
    }

    ## True when no additional operations may be admitted under `current_limit`.
    is_saturated : State -> Bool
    is_saturated = |state| state.in_flight >= state.current_limit

    ## Admit one operation if capacity remains, or return `Err(Saturated)`.
    acquire : State -> Try(State, [Saturated])
    acquire = |state| {
        if state.in_flight >= state.current_limit {
            Err(Saturated)
        } else {
            Ok({
                min_limit: state.min_limit,
                max_limit: state.max_limit,
                current_limit: state.current_limit,
                in_flight: state.in_flight + 1,
                step_up: state.step_up,
                backoff_bps: state.backoff_bps,
            })
        }
    }

    ## Release an in-flight operation after healthy completion, increasing `current_limit` by `step_up` up to `max_limit`.
    release_ok : State -> Try(State, [NoInFlight])
    release_ok = |state| {
        if state.in_flight == 0 {
            Err(NoInFlight)
        } else {
            grown = state.current_limit + state.step_up
            next_limit = if grown > state.max_limit { state.max_limit } else { grown }
            Ok({
                min_limit: state.min_limit,
                max_limit: state.max_limit,
                current_limit: next_limit,
                in_flight: state.in_flight - 1,
                step_up: state.step_up,
                backoff_bps: state.backoff_bps,
            })
        }
    }

    ## Release an in-flight operation after throttling or overload, scaling `current_limit` by `backoff_bps` down to `min_limit`.
    release_throttled : State -> Try(State, [NoInFlight])
    release_throttled = |state| {
        if state.in_flight == 0 {
            Err(NoInFlight)
        } else {
            scaled = (state.current_limit * state.backoff_bps) // 10_000
            next_limit = if scaled < state.min_limit { state.min_limit } else { scaled }
            Ok({
                min_limit: state.min_limit,
                max_limit: state.max_limit,
                current_limit: next_limit,
                in_flight: state.in_flight - 1,
                step_up: state.step_up,
                backoff_bps: state.backoff_bps,
            })
        }
    }
}

expect ConcurrencyCap.init(0, 10, 1, 5_000) == Err(InvalidConfig)
expect ConcurrencyCap.init(5, 4, 1, 5_000) == Err(InvalidConfig)
expect ConcurrencyCap.init(2, 10, 0, 5_000) == Err(InvalidConfig)
expect ConcurrencyCap.init(2, 10, 1, 0) == Err(InvalidConfig)
expect ConcurrencyCap.init(2, 10, 1, 10_000) == Err(InvalidConfig)
expect {
    match ConcurrencyCap.init(2, 10, 2, 5_000) {
        Ok(c0) => {
            flow_ok = match ConcurrencyCap.acquire(c0) {
                Ok(c1) => {
                    match ConcurrencyCap.acquire(c1) {
                        Ok(c2) => {
                            saturated_refusal = ConcurrencyCap.acquire(c2) == Err(Saturated)
                            match ConcurrencyCap.release_ok(c2) {
                                Ok(c3) => {
                                    match ConcurrencyCap.release_ok(c3) {
                                        Ok(c4) => {
                                            empty_refusal = ConcurrencyCap.release_ok(c4) == Err(NoInFlight)
                                            match ConcurrencyCap.acquire(c4) {
                                                Ok(c5) => {
                                                    match ConcurrencyCap.release_throttled(c5) {
                                                        Ok(c6) => {
                                                            saturated_refusal
                                                                and empty_refusal
                                                                and ConcurrencyCap.limit(c3) == 4
                                                                and ConcurrencyCap.limit(c4) == 6
                                                                and ConcurrencyCap.in_flight(c4) == 0
                                                                and ConcurrencyCap.limit(c6) == 3
                                                                and ConcurrencyCap.available(c6) == 3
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
                Err(_) => Bool.False
            }
            ConcurrencyCap.limit(c0) == 2
                and ConcurrencyCap.available(c0) == 2
                and ConcurrencyCap.is_saturated(c0) == Bool.False
                and flow_ok
        }
        Err(_) => Bool.False
    }
}
