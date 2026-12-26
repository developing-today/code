## Superseded by id-runtime RateLimit (#32030); new code should import that instead.
## Pure deterministic token-bucket rate shaper portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Uses integer refill rates (`refill_tokens` per `refill_period_ms`) and explicit `now_ms` clocks so all hosts agree.
TokenBucket := {}.{
    State : {
        capacity : U64,
        tokens : U64,
        refill_tokens : U64,
        refill_period_ms : U64,
        last_refill_ms : U64,
    }

    ## Create a full token bucket starting at `now_ms`.
    init : U64, U64, U64, U64 -> Try(State, [InvalidCapacity, InvalidRefill])
    init = |capacity, refill_tokens, refill_period_ms, now_ms| {
        if capacity == 0 {
            Err(InvalidCapacity)
        } else if refill_tokens == 0 or refill_period_ms == 0 {
            Err(InvalidRefill)
        } else {
            Ok({
                capacity: capacity,
                tokens: capacity,
                refill_tokens: refill_tokens,
                refill_period_ms: refill_period_ms,
                last_refill_ms: now_ms,
            })
        }
    }

    ## Advance the bucket clock to `now_ms` and credit completed refill periods (saturating at `capacity`).
    ## Monotonic: timestamps earlier than `last_refill_ms` leave state unchanged.
    refill : State, U64 -> State
    refill = |state, now_ms| {
        if now_ms <= state.last_refill_ms {
            state
        } else {
            elapsed = now_ms - state.last_refill_ms
            periods = elapsed // state.refill_period_ms
            if periods == 0 {
                state
            } else {
                added = periods * state.refill_tokens
                next_tokens = if state.tokens + added > state.capacity { state.capacity } else { state.tokens + added }
                advanced_ms = state.last_refill_ms + (periods * state.refill_period_ms)
                {
                    capacity: state.capacity,
                    tokens: next_tokens,
                    refill_tokens: state.refill_tokens,
                    refill_period_ms: state.refill_period_ms,
                    last_refill_ms: advanced_ms,
                }
            }
        }
    }

    ## Available tokens after refilling at `now_ms`.
    available : State, U64 -> U64
    available = |state, now_ms| refill(state, now_ms).tokens

    ## True when the bucket has zero tokens at `now_ms`.
    is_empty : State, U64 -> Bool
    is_empty = |state, now_ms| available(state, now_ms) == 0

    ## True when the bucket is at full capacity at `now_ms`.
    is_full : State, U64 -> Bool
    is_full = |state, now_ms| available(state, now_ms) >= state.capacity

    ## Attempt to consume `cost` tokens at `now_ms` (`1 <= cost <= capacity`).
    try_consume : State, U64, U64 -> Try(State, [InvalidCost, ExceedsCapacity, RateLimited])
    try_consume = |state, cost, now_ms| {
        if cost == 0 {
            Err(InvalidCost)
        } else if cost > state.capacity {
            Err(ExceedsCapacity)
        } else {
            refilled = refill(state, now_ms)
            if refilled.tokens < cost {
                Err(RateLimited)
            } else {
                Ok({
                    capacity: refilled.capacity,
                    tokens: refilled.tokens - cost,
                    refill_tokens: refilled.refill_tokens,
                    refill_period_ms: refilled.refill_period_ms,
                    last_refill_ms: refilled.last_refill_ms,
                })
            }
        }
    }

    ## Milliseconds until `cost` tokens will be available (`0` if already ready).
    time_until_ready : State, U64, U64 -> Try(U64, [InvalidCost, ExceedsCapacity])
    time_until_ready = |state, cost, now_ms| {
        if cost == 0 {
            Err(InvalidCost)
        } else if cost > state.capacity {
            Err(ExceedsCapacity)
        } else {
            refilled = refill(state, now_ms)
            if refilled.tokens >= cost {
                Ok(0)
            } else {
                deficit = cost - refilled.tokens
                needed_periods = ((deficit - 1) // refilled.refill_tokens) + 1
                target_ms = refilled.last_refill_ms + (needed_periods * refilled.refill_period_ms)
                if target_ms <= now_ms {
                    Ok(0)
                } else {
                    Ok(target_ms - now_ms)
                }
            }
        }
    }

    ## Remaining fill level in basis points (`0..10_000`) at `now_ms`.
    fill_bps : State, U64 -> U64
    fill_bps = |state, now_ms| {
        if state.capacity == 0 {
            0
        } else {
            (available(state, now_ms) * 10_000) // state.capacity
        }
    }
}

expect TokenBucket.init(0, 2, 1000, 0) == Err(InvalidCapacity)
expect TokenBucket.init(10, 0, 1000, 0) == Err(InvalidRefill)
expect TokenBucket.init(10, 2, 0, 0) == Err(InvalidRefill)
expect TokenBucket.init(10, 2, 1000, 500) == Ok({ capacity: 10, tokens: 10, refill_tokens: 2, refill_period_ms: 1000, last_refill_ms: 500 })
expect TokenBucket.try_consume({ capacity: 10, tokens: 10, refill_tokens: 2, refill_period_ms: 1000, last_refill_ms: 0 }, 0, 0) == Err(InvalidCost)
expect TokenBucket.try_consume({ capacity: 10, tokens: 10, refill_tokens: 2, refill_period_ms: 1000, last_refill_ms: 0 }, 11, 0) == Err(ExceedsCapacity)
expect TokenBucket.try_consume({ capacity: 10, tokens: 10, refill_tokens: 2, refill_period_ms: 1000, last_refill_ms: 0 }, 4, 100) == Ok({ capacity: 10, tokens: 6, refill_tokens: 2, refill_period_ms: 1000, last_refill_ms: 0 })
expect TokenBucket.try_consume({ capacity: 10, tokens: 2, refill_tokens: 2, refill_period_ms: 1000, last_refill_ms: 0 }, 5, 500) == Err(RateLimited)
expect TokenBucket.available({ capacity: 10, tokens: 2, refill_tokens: 2, refill_period_ms: 1000, last_refill_ms: 0 }, 2500) == 6
expect TokenBucket.available({ capacity: 10, tokens: 8, refill_tokens: 5, refill_period_ms: 1000, last_refill_ms: 1000 }, 500) == 8
expect TokenBucket.is_empty({ capacity: 10, tokens: 0, refill_tokens: 2, refill_period_ms: 1000, last_refill_ms: 0 }, 999) == Bool.True
expect TokenBucket.is_full({ capacity: 10, tokens: 6, refill_tokens: 2, refill_period_ms: 1000, last_refill_ms: 0 }, 3000) == Bool.True
expect TokenBucket.time_until_ready({ capacity: 10, tokens: 2, refill_tokens: 2, refill_period_ms: 1000, last_refill_ms: 0 }, 5, 400) == Ok(1600)
expect TokenBucket.time_until_ready({ capacity: 10, tokens: 6, refill_tokens: 2, refill_period_ms: 1000, last_refill_ms: 0 }, 4, 400) == Ok(0)
expect TokenBucket.fill_bps({ capacity: 10, tokens: 3, refill_tokens: 2, refill_period_ms: 1000, last_refill_ms: 0 }, 1000) == 5_000
