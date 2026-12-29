## Pure deterministic dead-letter retry and quarantine cap controller portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks consecutive failure attempts, bounded quarantine slots, and overflow drops so poison messages never starve workers.
DeadLetterCap := {}.{
    FailureAction : [Retry, Quarantined, Dropped]

    State : {
        max_attempts : U64,
        max_quarantined : U64,
        attempts : U64,
        quarantined : U64,
        dropped : U64,
    }

    FailureResult : {
        state : State,
        action : FailureAction,
    }

    ## Create a dead-letter controller with `max_attempts > 0` and `max_quarantined > 0`.
    init : U64, U64 -> Try(State, [InvalidConfig])
    init = |max_attempts, max_quarantined| {
        if max_attempts == 0 or max_quarantined == 0 {
            Err(InvalidConfig)
        } else {
            Ok({
                max_attempts: max_attempts,
                max_quarantined: max_quarantined,
                attempts: 0,
                quarantined: 0,
                dropped: 0,
            })
        }
    }

    ## Remaining attempts before the active item is quarantined or dropped.
    remaining_attempts : State -> U64
    remaining_attempts = |state| {
        if state.attempts >= state.max_attempts { 0 } else { state.max_attempts - state.attempts }
    }

    ## True while additional retry attempts remain for the active item.
    should_retry : State -> Bool
    should_retry = |state| state.attempts < state.max_attempts

    ## True once the dead-letter quarantine buffer has reached `max_quarantined`.
    is_quarantine_full : State -> Bool
    is_quarantine_full = |state| state.quarantined >= state.max_quarantined

    ## Clear consecutive attempt count after a healthy delivery while preserving quarantine telemetry.
    record_success : State -> State
    record_success = |state| {
        {
            max_attempts: state.max_attempts,
            max_quarantined: state.max_quarantined,
            attempts: 0,
            quarantined: state.quarantined,
            dropped: state.dropped,
        }
    }

    ## Record a failed attempt: returns `Retry` until `max_attempts`, then `Quarantined` if space remains, else `Dropped`.
    record_failure : State -> FailureResult
    record_failure = |state| {
        next_attempts = state.attempts + 1
        if next_attempts < state.max_attempts {
            next_state = {
                max_attempts: state.max_attempts,
                max_quarantined: state.max_quarantined,
                attempts: next_attempts,
                quarantined: state.quarantined,
                dropped: state.dropped,
            }
            { state: next_state, action: Retry }
        } else if state.quarantined < state.max_quarantined {
            next_state = {
                max_attempts: state.max_attempts,
                max_quarantined: state.max_quarantined,
                attempts: 0,
                quarantined: state.quarantined + 1,
                dropped: state.dropped,
            }
            { state: next_state, action: Quarantined }
        } else {
            next_state = {
                max_attempts: state.max_attempts,
                max_quarantined: state.max_quarantined,
                attempts: 0,
                quarantined: state.quarantined,
                dropped: state.dropped + 1,
            }
            { state: next_state, action: Dropped }
        }
    }
}

expect DeadLetterCap.init(0, 2) == Err(InvalidConfig)
expect DeadLetterCap.init(2, 0) == Err(InvalidConfig)
expect {
    match DeadLetterCap.init(2, 1) {
        Ok(s0) => {
            r1 = DeadLetterCap.record_failure(s0)
            r2 = DeadLetterCap.record_failure(r1.state)
            r3 = DeadLetterCap.record_failure(r2.state)
            r4 = DeadLetterCap.record_failure(r3.state)
            recovered = DeadLetterCap.record_success(r3.state)
            r1.action == Retry
                and DeadLetterCap.remaining_attempts(r1.state) == 1
                and r2.action == Quarantined
                and r2.state.quarantined == 1
                and DeadLetterCap.is_quarantine_full(r2.state) == Bool.True
                and r3.action == Retry
                and recovered.attempts == 0
                and recovered.quarantined == 1
                and r4.action == Dropped
                and r4.state.dropped == 1
        }
        Err(_) => Bool.False
    }
}
