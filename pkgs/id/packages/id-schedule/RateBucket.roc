## Pure deterministic integer token-bucket rate limiter for cross-platform Roc apps.
# ABI drift-audit note: pure deterministic Roc library module in
# `pkgs/id/packages/id-schedule/package.roc` with zero host FFI bindings.
# Authoritative Roc/WASM host ABI contracts live in `pkgs/id/examples/roc-world/ABI.md`,
# `pkgs/id/examples/roc-world/platform.roc`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
# `pkgs/id/examples/roc-web-wasm/platform.roc`, and `pkgs/id/examples/roc-stdio/platform.roc`
# (Refs #20792, Refs #20785).
RateBucket := {}.{
    Bucket : {
        capacity : U64,
        tokens : U64,
        refill_per_window : U64,
        window_ms : U64,
        last_refill_ms : U64,
    }

    ## Create a full token bucket starting at `now_ms`.
    make : U64, U64, U64, U64 -> Try(Bucket, [InvalidConfig])
    make = |capacity, refill_per_window, window_ms, now_ms| {
        if capacity == 0 or refill_per_window == 0 or window_ms == 0 {
            Err(InvalidConfig)
        } else {
            Ok({
                capacity: capacity,
                tokens: capacity,
                refill_per_window: refill_per_window,
                window_ms: window_ms,
                last_refill_ms: now_ms,
            })
        }
    }

    ## Advance the bucket clock to `now_ms`, refilling whole elapsed windows up to `capacity`.
    refill : Bucket, U64 -> Bucket
    refill = |bucket, now_ms| {
        if now_ms <= bucket.last_refill_ms {
            bucket
        } else {
            elapsed = now_ms - bucket.last_refill_ms
            windows = elapsed / bucket.window_ms
            if windows == 0 {
                bucket
            } else {
                added = windows * bucket.refill_per_window
                next_tokens = if bucket.tokens + added >= bucket.capacity {
                    bucket.capacity
                } else {
                    bucket.tokens + added
                }
                {
                    ..bucket,
                    tokens: next_tokens,
                    last_refill_ms: bucket.last_refill_ms + windows * bucket.window_ms,
                }
            }
        }
    }

    ## Attempt to consume `cost` tokens at `now_ms`, returning the updated bucket or `Err(RateLimited)`.
    try_take : Bucket, U64, U64 -> Try(Bucket, [ExceedsCapacity, RateLimited])
    try_take = |bucket, cost, now_ms| {
        if cost > bucket.capacity {
            Err(ExceedsCapacity)
        } else {
            updated = refill(bucket, now_ms)
            if updated.tokens < cost {
                Err(RateLimited)
            } else {
                Ok({ ..updated, tokens: updated.tokens - cost })
            }
        }
    }

    ## Tokens currently available at `now_ms` without mutating the caller's bucket.
    available : Bucket, U64 -> U64
    available = |bucket, now_ms| refill(bucket, now_ms).tokens

    ## True when the bucket is at full capacity at `now_ms`.
    is_full : Bucket, U64 -> Bool
    is_full = |bucket, now_ms| available(bucket, now_ms) == bucket.capacity

    ## Milliseconds remaining from `now_ms` until `cost` tokens become available (0 if ready now).
    ms_until_ready : Bucket, U64, U64 -> Try(U64, [ExceedsCapacity])
    ms_until_ready = |bucket, cost, now_ms| {
        if cost > bucket.capacity {
            Err(ExceedsCapacity)
        } else {
            updated = refill(bucket, now_ms)
            if updated.tokens >= cost {
                Ok(0)
            } else {
                deficit = cost - updated.tokens
                needed_windows = (deficit + updated.refill_per_window - 1) / updated.refill_per_window
                ready_at = updated.last_refill_ms + needed_windows * updated.window_ms
                if ready_at <= now_ms {
                    Ok(0)
                } else {
                    Ok(ready_at - now_ms)
                }
            }
        }
    }
}

expect RateBucket.make(0, 1, 1000, 0) == Err(InvalidConfig)
expect RateBucket.make(5, 0, 1000, 0) == Err(InvalidConfig)
expect RateBucket.make(5, 1, 0, 0) == Err(InvalidConfig)
expect {
    match RateBucket.make(4, 2, 1000, 100) {
        Err(_) => Bool.False
        Ok(b0) => match RateBucket.try_take(b0, 3, 100) {
            Err(_) => Bool.False
            Ok(b1) =>
                b1.tokens == 1
                    and RateBucket.try_take(b1, 2, 500) == Err(RateLimited)
                    and RateBucket.ms_until_ready(b1, 2, 500) == Ok(600)
                    and RateBucket.available(b1, 1100) == 3
                    and RateBucket.is_full(b1, 2100)
                    and RateBucket.try_take(b1, 5, 2100) == Err(ExceedsCapacity)
        }
    }
}
