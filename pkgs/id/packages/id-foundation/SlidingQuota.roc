## Pure deterministic fixed-window quota tracker portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Enforces hard per-window usage limits, tracks automatic window rollover by timestamp, and computes basis-point utilization.
SlidingQuota := {}.{
    State : {
        limit : U64,
        window_ms : U64,
        window_start_ms : U64,
        used : U64,
    }

    ## Initialize a quota tracker with `limit > 0` and `window_ms > 0`.
    init : U64, U64, U64 -> Try(State, [InvalidLimit, InvalidWindow])
    init = |limit, window_ms, start_ms| {
        if limit == 0 {
            Err(InvalidLimit)
        } else if window_ms == 0 {
            Err(InvalidWindow)
        } else {
            Ok({
                limit: limit,
                window_ms: window_ms,
                window_start_ms: start_ms,
                used: 0,
            })
        }
    }

    ## Advance the active window to `now_ms`, resetting `used` to `0` if `now_ms` crosses a window boundary.
    align_at : State, U64 -> State
    align_at = |quota, now_ms| {
        if now_ms < quota.window_start_ms {
            quota
        } else {
            elapsed = now_ms - quota.window_start_ms
            if elapsed < quota.window_ms {
                quota
            } else {
                windows_passed = elapsed // quota.window_ms
                {
                    limit: quota.limit,
                    window_ms: quota.window_ms,
                    window_start_ms: quota.window_start_ms + (windows_passed * quota.window_ms),
                    used: 0,
                }
            }
        }
    }

    ## Remaining quota available in the active window at `now_ms`.
    remaining_at : State, U64 -> U64
    remaining_at = |quota, now_ms| {
        active = align_at(quota, now_ms)
        if active.used >= active.limit {
            0
        } else {
            active.limit - active.used
        }
    }

    ## Utilization in basis points `[0, 10000]` for the active window at `now_ms`.
    utilization_bps : State, U64 -> U64
    utilization_bps = |quota, now_ms| {
        active = align_at(quota, now_ms)
        if active.used >= active.limit {
            10000
        } else {
            (active.used * 10000) // active.limit
        }
    }

    ## Consume `amount` units at `now_ms`, or fail closed with `QuotaExceeded`.
    try_consume : State, U64, U64 -> Try(State, [QuotaExceeded])
    try_consume = |quota, amount, now_ms| {
        active = align_at(quota, now_ms)
        if amount > active.limit - active.used {
            Err(QuotaExceeded)
        } else {
            Ok({
                limit: active.limit,
                window_ms: active.window_ms,
                window_start_ms: active.window_start_ms,
                used: active.used + amount,
            })
        }
    }
}

expect SlidingQuota.init(0, 60000, 0) == Err(InvalidLimit)
expect SlidingQuota.init(100, 0, 0) == Err(InvalidWindow)

expect {
    match SlidingQuota.init(100, 1000, 5000) {
        Ok(q0) =>
            match SlidingQuota.try_consume(q0, 25, 5200) {
                Ok(q1) =>
                    SlidingQuota.remaining_at(q1, 5200) == 75
                        and SlidingQuota.utilization_bps(q1, 5200) == 2500
                        and SlidingQuota.try_consume(q1, 76, 5999) == Err(QuotaExceeded)
                        and SlidingQuota.remaining_at(q1, 6000) == 100
                        and SlidingQuota.utilization_bps(q1, 6000) == 0
                Err(_) => Bool.False
            }
        Err(_) => Bool.False
    }
}
