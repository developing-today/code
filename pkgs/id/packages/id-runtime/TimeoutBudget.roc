## Pure deterministic deadline and nested sub-operation budget tracker portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Uses explicit `now_ms` clocks so parent deadlines propagate safely to child RPCs without hidden wall-clock state.
TimeoutBudget := {}.{
    State : {
        started_at_ms : U64,
        budget_ms : U64,
    }

    ## Create a timeout budget starting at `now_ms` with `budget_ms > 0`.
    init : U64, U64 -> Try(State, [InvalidBudget])
    init = |budget_ms, now_ms| {
        if budget_ms == 0 {
            Err(InvalidBudget)
        } else {
            Ok({ started_at_ms: now_ms, budget_ms: budget_ms })
        }
    }

    ## Absolute expiration timestamp in milliseconds.
    deadline_ms : State -> U64
    deadline_ms = |state| state.started_at_ms + state.budget_ms

    ## Elapsed time since budget start (`0` on backward clock skew).
    elapsed_ms : State, U64 -> U64
    elapsed_ms = |state, now_ms| {
        if now_ms <= state.started_at_ms { 0 } else { now_ms - state.started_at_ms }
    }

    ## Remaining milliseconds before deadline (`0` once expired).
    remaining_ms : State, U64 -> U64
    remaining_ms = |state, now_ms| {
        dl = deadline_ms(state)
        if now_ms >= dl { 0 } else { dl - now_ms }
    }

    ## True when `now_ms` has reached or passed the deadline.
    is_expired : State, U64 -> Bool
    is_expired = |state, now_ms| now_ms >= deadline_ms(state)

    ## True when at least `needed_ms` remains before expiration.
    has_at_least : State, U64, U64 -> Bool
    has_at_least = |state, needed_ms, now_ms| remaining_ms(state, now_ms) >= needed_ms

    ## Derive a child budget capped by both `cap_ms` and the parent's remaining budget.
    child_budget : State, U64, U64 -> Try(State, [Expired, InvalidBudget])
    child_budget = |parent, cap_ms, now_ms| {
        if cap_ms == 0 {
            Err(InvalidBudget)
        } else {
            rem = remaining_ms(parent, now_ms)
            if rem == 0 {
                Err(Expired)
            } else {
                effective = if cap_ms < rem { cap_ms } else { rem }
                Ok({ started_at_ms: now_ms, budget_ms: effective })
            }
        }
    }
}

expect TimeoutBudget.init(0, 1_000) == Err(InvalidBudget)
expect TimeoutBudget.init(5_000, 1_000) == Ok({ started_at_ms: 1_000, budget_ms: 5_000 })
expect TimeoutBudget.deadline_ms({ started_at_ms: 1_000, budget_ms: 5_000 }) == 6_000
expect TimeoutBudget.elapsed_ms({ started_at_ms: 1_000, budget_ms: 5_000 }, 800) == 0
expect TimeoutBudget.elapsed_ms({ started_at_ms: 1_000, budget_ms: 5_000 }, 2_500) == 1_500
expect TimeoutBudget.remaining_ms({ started_at_ms: 1_000, budget_ms: 5_000 }, 2_500) == 3_500
expect TimeoutBudget.is_expired({ started_at_ms: 1_000, budget_ms: 5_000 }, 6_000) == Bool.True
expect TimeoutBudget.has_at_least({ started_at_ms: 1_000, budget_ms: 5_000 }, 3_500, 2_500) == Bool.True
expect TimeoutBudget.has_at_least({ started_at_ms: 1_000, budget_ms: 5_000 }, 3_501, 2_500) == Bool.False
expect TimeoutBudget.child_budget({ started_at_ms: 1_000, budget_ms: 5_000 }, 2_000, 2_500) == Ok({ started_at_ms: 2_500, budget_ms: 2_000 })
expect TimeoutBudget.child_budget({ started_at_ms: 1_000, budget_ms: 5_000 }, 4_000, 2_500) == Ok({ started_at_ms: 2_500, budget_ms: 3_500 })
expect TimeoutBudget.child_budget({ started_at_ms: 1_000, budget_ms: 5_000 }, 1_000, 6_000) == Err(Expired)
expect TimeoutBudget.child_budget({ started_at_ms: 1_000, budget_ms: 5_000 }, 0, 2_500) == Err(InvalidBudget)
