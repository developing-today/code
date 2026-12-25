## Pure deterministic hedged-request fan-out timer portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Schedules bounded speculative retries at explicit `now_ms` checkpoints to trim tail latency without wall-clock coupling.
HedgeTimer := {}.{
    State : {
        started_at_ms : U64,
        hedge_delay_ms : U64,
        max_hedges : U64,
        launched : U64,
    }

    ## Create a hedge timer with `hedge_delay_ms > 0` and `max_hedges > 0`.
    init : U64, U64, U64 -> Try(State, [InvalidConfig])
    init = |hedge_delay_ms, max_hedges, now_ms| {
        if hedge_delay_ms == 0 or max_hedges == 0 {
            Err(InvalidConfig)
        } else {
            Ok({
                started_at_ms: now_ms,
                hedge_delay_ms: hedge_delay_ms,
                max_hedges: max_hedges,
                launched: 0,
            })
        }
    }

    ## Remaining speculative hedges allowed before hitting `max_hedges`.
    remaining_hedges : State -> U64
    remaining_hedges = |state| {
        if state.launched >= state.max_hedges { 0 } else { state.max_hedges - state.launched }
    }

    ## True when at least one additional hedge may still be launched.
    can_hedge : State -> Bool
    can_hedge = |state| state.launched < state.max_hedges

    ## Total attempts issued so far (primary request plus launched hedges).
    total_attempts : State -> U64
    total_attempts = |state| 1 + state.launched

    ## Timestamp in milliseconds when the next hedge becomes due.
    next_hedge_at_ms : State -> U64
    next_hedge_at_ms = |state| state.started_at_ms + ((state.launched + 1) * state.hedge_delay_ms)

    ## True when another hedge is permitted and `now_ms` has reached `next_hedge_at_ms`.
    should_launch : State, U64 -> Bool
    should_launch = |state, now_ms| can_hedge(state) and now_ms >= next_hedge_at_ms(state)

    ## Record launching a hedge at `now_ms`, refusing if exhausted or not yet due.
    record_launch : State, U64 -> Try(State, [BudgetExhausted, NotDue])
    record_launch = |state, now_ms| {
        if state.launched >= state.max_hedges {
            Err(BudgetExhausted)
        } else if now_ms < next_hedge_at_ms(state) {
            Err(NotDue)
        } else {
            Ok({
                started_at_ms: state.started_at_ms,
                hedge_delay_ms: state.hedge_delay_ms,
                max_hedges: state.max_hedges,
                launched: state.launched + 1,
            })
        }
    }
}

expect HedgeTimer.init(0, 2, 1_000) == Err(InvalidConfig)
expect HedgeTimer.init(100, 0, 1_000) == Err(InvalidConfig)
expect {
    match HedgeTimer.init(100, 2, 1_000) {
        Ok(t0) => {
            step1_ok = match HedgeTimer.record_launch(t0, 1_100) {
                Ok(t1) => {
                    step2_ok = match HedgeTimer.record_launch(t1, 1_200) {
                        Ok(t2) => {
                            HedgeTimer.can_hedge(t2) == Bool.False
                                and HedgeTimer.remaining_hedges(t2) == 0
                                and HedgeTimer.total_attempts(t2) == 3
                                and HedgeTimer.record_launch(t2, 1_300) == Err(BudgetExhausted)
                        }
                        Err(_) => Bool.False
                    }
                    HedgeTimer.next_hedge_at_ms(t1) == 1_200
                        and HedgeTimer.remaining_hedges(t1) == 1
                        and HedgeTimer.total_attempts(t1) == 2
                        and HedgeTimer.record_launch(t1, 1_150) == Err(NotDue)
                        and step2_ok
                }
                Err(_) => Bool.False
            }
            HedgeTimer.next_hedge_at_ms(t0) == 1_100
                and HedgeTimer.should_launch(t0, 900) == Bool.False
                and HedgeTimer.should_launch(t0, 1_099) == Bool.False
                and HedgeTimer.should_launch(t0, 1_100) == Bool.True
                and step1_ok
        }
        Err(_) => Bool.False
    }
}
