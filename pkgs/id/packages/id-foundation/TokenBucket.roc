## Pure deterministic integer token-bucket rate limiter portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Supports discrete tick-based refills capped at capacity, atomic multi-token consumption, and exact wait-tick calculation.
TokenBucket := {}.{
    State : {
        capacity : U64,
        refill_per_tick : U64,
        tokens : U64,
        last_tick : U64,
    }

    ## Initialize a token bucket with `capacity > 0` and `refill_per_tick > 0`, clamping `initial_tokens` to `capacity`.
    init : U64, U64, U64, U64 -> Try(State, [InvalidCapacity, InvalidRefillRate])
    init = |capacity, refill_per_tick, initial_tokens, start_tick| {
        if capacity == 0 {
            Err(InvalidCapacity)
        } else if refill_per_tick == 0 {
            Err(InvalidRefillRate)
        } else {
            clamped = if initial_tokens > capacity { capacity } else { initial_tokens }
            Ok({
                capacity: capacity,
                refill_per_tick: refill_per_tick,
                tokens: clamped,
                last_tick: start_tick,
            })
        }
    }

    ## Advance the bucket to `now_tick` (clamping clock skew when `now_tick < last_tick`) and refill up to `capacity`.
    refill_at : State, U64 -> State
    refill_at = |bucket, now_tick| {
        if now_tick <= bucket.last_tick {
            bucket
        } else {
            elapsed = now_tick - bucket.last_tick
            deficit = bucket.capacity - bucket.tokens
            max_ticks_needed =
                if deficit == 0 {
                    0
                } else {
                    ((deficit - 1) // bucket.refill_per_tick) + 1
                }
            next_tokens =
                if elapsed >= max_ticks_needed {
                    bucket.capacity
                } else {
                    bucket.tokens + (elapsed * bucket.refill_per_tick)
                }
            {
                capacity: bucket.capacity,
                refill_per_tick: bucket.refill_per_tick,
                tokens: next_tokens,
                last_tick: now_tick,
            }
        }
    }

    ## Available tokens at `now_tick` after applying any pending refill.
    tokens_at : State, U64 -> U64
    tokens_at = |bucket, now_tick| refill_at(bucket, now_tick).tokens

    ## True when `cost` tokens can be consumed at `now_tick`.
    can_take : State, U64, U64 -> Bool
    can_take = |bucket, cost, now_tick| cost <= tokens_at(bucket, now_tick)

    ## Refill to `now_tick` and consume `cost` tokens, or fail closed with `ExceedsCapacity` / `InsufficientTokens`.
    try_take : State, U64, U64 -> Try(State, [ExceedsCapacity, InsufficientTokens])
    try_take = |bucket, cost, now_tick| {
        if cost > bucket.capacity {
            Err(ExceedsCapacity)
        } else {
            updated = refill_at(bucket, now_tick)
            if cost > updated.tokens {
                Err(InsufficientTokens)
            } else {
                Ok({
                    capacity: updated.capacity,
                    refill_per_tick: updated.refill_per_tick,
                    tokens: updated.tokens - cost,
                    last_tick: updated.last_tick,
                })
            }
        }
    }

    ## Minimum additional ticks after `now_tick` until `cost` tokens are available, or `Err(ExceedsCapacity)`.
    ticks_until_ready : State, U64, U64 -> Try(U64, [ExceedsCapacity])
    ticks_until_ready = |bucket, cost, now_tick| {
        if cost > bucket.capacity {
            Err(ExceedsCapacity)
        } else {
            avail = tokens_at(bucket, now_tick)
            if cost <= avail {
                Ok(0)
            } else {
                missing = cost - avail
                Ok(((missing - 1) // bucket.refill_per_tick) + 1)
            }
        }
    }
}

expect TokenBucket.init(0, 5, 0, 0) == Err(InvalidCapacity)
expect TokenBucket.init(10, 0, 0, 0) == Err(InvalidRefillRate)

expect {
    match TokenBucket.init(10, 3, 25, 100) {
        Ok(bucket) =>
            TokenBucket.tokens_at(bucket, 100) == 10
                and TokenBucket.tokens_at(bucket, 90) == 10
                and TokenBucket.can_take(bucket, 10, 100) == Bool.True
                and TokenBucket.try_take(bucket, 11, 100) == Err(ExceedsCapacity)
        Err(_) => Bool.False
    }
}

expect {
    match TokenBucket.init(10, 3, 10, 0) {
        Ok(b0) =>
            match TokenBucket.try_take(b0, 8, 0) {
                Ok(b1) =>
                    TokenBucket.tokens_at(b1, 0) == 2
                        and TokenBucket.try_take(b1, 5, 0) == Err(InsufficientTokens)
                        and TokenBucket.ticks_until_ready(b1, 5, 0) == Ok(1)
                        and TokenBucket.ticks_until_ready(b1, 6, 0) == Ok(2)
                        and TokenBucket.tokens_at(b1, 2) == 8
                        and TokenBucket.tokens_at(b1, 10) == 10
                Err(_) => Bool.False
            }
        Err(_) => Bool.False
    }
}
