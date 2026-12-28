## Pure monotonic token-bucket rate limiter portable across CLI, desktop, web, Android, and cloud hosts.
RateLimit := {}.{
    Bucket : {
        capacity : U64,
        tokens : U64,
        refill_per_sec : U64,
        last_ms : U64,
    }

    Decision : {
        allowed : Bool,
        bucket : Bucket,
        wait_ms : U64,
    }

    u64_max : U64
    u64_max = 18446744073709551615

    ## Initialize a full token bucket at `now_ms`.
    ## Rejects zero capacity or zero refill rate.
    init : U64, U64, U64 -> Try(Bucket, [InvalidConfig])
    init = |capacity, refill_per_sec, now_ms| {
        if capacity == 0 or refill_per_sec == 0 {
            Err(InvalidConfig)
        } else {
            Ok({
                capacity,
                tokens: capacity,
                refill_per_sec,
                last_ms: now_ms,
            })
        }
    }

    ## Advance the bucket clock to `now_ms`, refilling tokens without exceeding `capacity`.
    ## Non-monotonic timestamps (`now_ms <= bucket.last_ms`) leave the bucket unchanged.
    refill : Bucket, U64 -> Bucket
    refill = |bucket, now_ms| {
        if now_ms <= bucket.last_ms {
            bucket
        } else {
            elapsed_ms = now_ms - bucket.last_ms
            added =
                if elapsed_ms <= u64_max / bucket.refill_per_sec {
                    (elapsed_ms * bucket.refill_per_sec) / 1000
                } else {
                    (elapsed_ms / 1000) * bucket.refill_per_sec
                }
            if added == 0 {
                bucket
            } else {
                next_tokens =
                    if bucket.tokens >= bucket.capacity or added >= bucket.capacity - bucket.tokens {
                        bucket.capacity
                    } else {
                        bucket.tokens + added
                    }
                consumed_ms =
                    if added <= u64_max / 1000 {
                        (added * 1000) / bucket.refill_per_sec
                    } else {
                        elapsed_ms
                    }
                next_ms =
                    if next_tokens == bucket.capacity {
                        now_ms
                    } else if bucket.last_ms > u64_max - consumed_ms {
                        now_ms
                    } else {
                        bucket.last_ms + consumed_ms
                    }
                {
                    capacity: bucket.capacity,
                    tokens: next_tokens,
                    refill_per_sec: bucket.refill_per_sec,
                    last_ms: next_ms,
                }
            }
        }
    }

    ## Number of tokens currently available at `now_ms` without mutating caller state.
    available : Bucket, U64 -> U64
    available = |bucket, now_ms| refill(bucket, now_ms).tokens

    ## Minimum wait in milliseconds before `cost` tokens become available.
    ## Returns `Err(ExceedsCapacity)` when `cost > bucket.capacity`.
    wait_ms : Bucket, U64, U64 -> Try(U64, [ExceedsCapacity])
    wait_ms = |bucket, cost, now_ms| {
        if cost > bucket.capacity {
            Err(ExceedsCapacity)
        } else {
            fresh = refill(bucket, now_ms)
            if fresh.tokens >= cost {
                Ok(0)
            } else {
                deficit = cost - fresh.tokens
                numerator =
                    if deficit <= (u64_max - bucket.refill_per_sec) / 1000 {
                        deficit * 1000 + bucket.refill_per_sec - 1
                    } else {
                        u64_max
                    }
                Ok(numerator / bucket.refill_per_sec)
            }
        }
    }

    ## Attempt to consume `cost` tokens at `now_ms`.
    ## Returns `Err(ExceedsCapacity)` if `cost > bucket.capacity`.
    try_take : Bucket, U64, U64 -> Try(Decision, [ExceedsCapacity])
    try_take = |bucket, cost, now_ms| {
        if cost > bucket.capacity {
            Err(ExceedsCapacity)
        } else {
            fresh = refill(bucket, now_ms)
            if fresh.tokens >= cost {
                next = {
                    capacity: fresh.capacity,
                    tokens: fresh.tokens - cost,
                    refill_per_sec: fresh.refill_per_sec,
                    last_ms: fresh.last_ms,
                }
                Ok({ allowed: Bool.True, bucket: next, wait_ms: 0 })
            } else {
                wait = match wait_ms(fresh, cost, now_ms) {
                    Ok(ms) => ms
                    Err(_) => 0
                }
                Ok({ allowed: Bool.False, bucket: fresh, wait_ms: wait })
            }
        }
    }
}

expect RateLimit.init(0, 10, 0) == Err(InvalidConfig)
expect RateLimit.init(10, 0, 0) == Err(InvalidConfig)
expect {
    match RateLimit.init(5, 2, 1000) {
        Err(_) => Bool.False
        Ok(b0) => match RateLimit.try_take(b0, 3, 1000) {
            Err(_) => Bool.False
            Ok(d1) => {
                d1.allowed
                    and d1.bucket.tokens == 2
                    and d1.wait_ms == 0
                    and RateLimit.available(d1.bucket, 2000) == 4
                    and RateLimit.available(d1.bucket, 5000) == 5
            }
        }
    }
}
expect {
    match RateLimit.init(4, 2, 1000) {
        Err(_) => Bool.False
        Ok(b0) => match RateLimit.try_take(b0, 4, 1000) {
            Err(_) => Bool.False
            Ok(d1) => match RateLimit.try_take(d1.bucket, 1, 1000) {
                Err(_) => Bool.False
                Ok(d2) => !d2.allowed and d2.wait_ms == 500
            }
        }
    }
}
expect {
    match RateLimit.init(2, 1, 0) {
        Err(_) => Bool.False
        Ok(b0) => RateLimit.try_take(b0, 3, 0) == Err(ExceedsCapacity)
    }
}
