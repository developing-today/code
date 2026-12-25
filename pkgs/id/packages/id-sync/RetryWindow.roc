## Pure deterministic capped exponential sync retry schedule portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks attempt counts, next-retry timestamps, and capped doubling delays using explicit `now_ms` clocks.
RetryWindow := {}.{
    State : {
        base_delay_ms : U64,
        max_delay_ms : U64,
        max_attempts : U64,
        attempts : U64,
        current_delay_ms : U64,
        next_retry_at_ms : U64,
    }

    ## Create a fresh retry schedule (`base_delay_ms > 0`, `base_delay_ms <= max_delay_ms`, `max_attempts > 0`).
    init : U64, U64, U64 -> Try(State, [InvalidConfig])
    init = |base_delay_ms, max_delay_ms, max_attempts| {
        if base_delay_ms == 0 or base_delay_ms > max_delay_ms or max_attempts == 0 {
            Err(InvalidConfig)
        } else {
            Ok({
                base_delay_ms: base_delay_ms,
                max_delay_ms: max_delay_ms,
                max_attempts: max_attempts,
                attempts: 0,
                current_delay_ms: 0,
                next_retry_at_ms: 0,
            })
        }
    }

    ## True when all configured retry attempts have been consumed.
    is_exhausted : State -> Bool
    is_exhausted = |state| state.attempts >= state.max_attempts

    ## Remaining attempts before exhaustion.
    remaining_attempts : State -> U64
    remaining_attempts = |state| {
        if state.attempts >= state.max_attempts { 0 } else { state.max_attempts - state.attempts }
    }

    ## True when another attempt is allowed at `now_ms`.
    can_retry_at : State, U64 -> Bool
    can_retry_at = |state, now_ms| {
        (not is_exhausted(state)) and now_ms >= state.next_retry_at_ms
    }

    ## Record a failed sync attempt at `now_ms` and schedule the next capped backoff delay.
    record_failure : State, U64 -> State
    record_failure = |state, now_ms| {
        next_attempts = state.attempts + 1
        raw_delay = if state.attempts == 0 { state.base_delay_ms } else { state.current_delay_ms * 2 }
        capped_delay = if raw_delay > state.max_delay_ms { state.max_delay_ms } else { raw_delay }
        {
            base_delay_ms: state.base_delay_ms,
            max_delay_ms: state.max_delay_ms,
            max_attempts: state.max_attempts,
            attempts: next_attempts,
            current_delay_ms: capped_delay,
            next_retry_at_ms: now_ms + capped_delay,
        }
    }

    ## Reset attempts and delay after a successful sync.
    record_success : State -> State
    record_success = |state| {
        {
            base_delay_ms: state.base_delay_ms,
            max_delay_ms: state.max_delay_ms,
            max_attempts: state.max_attempts,
            attempts: 0,
            current_delay_ms: 0,
            next_retry_at_ms: 0,
        }
    }
}

expect RetryWindow.init(0, 10_000, 3) == Err(InvalidConfig)
expect RetryWindow.init(2_000, 1_000, 3) == Err(InvalidConfig)
expect RetryWindow.init(1_000, 10_000, 0) == Err(InvalidConfig)
expect {
    match RetryWindow.init(1_000, 3_000, 3) {
        Ok(s0) => {
            s1 = RetryWindow.record_failure(s0, 100)
            s2 = RetryWindow.record_failure(s1, 1_100)
            s3 = RetryWindow.record_failure(s2, 3_100)
            s_ok = RetryWindow.record_success(s2)
            s1.current_delay_ms == 1_000
                and s1.next_retry_at_ms == 1_100
                and RetryWindow.can_retry_at(s1, 1_099) == Bool.False
                and RetryWindow.can_retry_at(s1, 1_100) == Bool.True
                and s2.current_delay_ms == 2_000
                and s3.current_delay_ms == 3_000
                and RetryWindow.is_exhausted(s3) == Bool.True
                and RetryWindow.remaining_attempts(s3) == 0
                and RetryWindow.can_retry_at(s3, 99_999) == Bool.False
                and s_ok.attempts == 0
                and s_ok.next_retry_at_ms == 0
        }
        Err(_) => Bool.False
    }
}
