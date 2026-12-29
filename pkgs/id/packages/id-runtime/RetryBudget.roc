## Pure deterministic sliding-window retry budget to prevent retry storms across platforms.
RetryBudget := {}.{
    bps_scale : U64
    bps_scale = 10000

    ## Create a new retry budget with a window duration (`window_ms > 0`),
    ## basis-point retry cap (`retry_ratio_bps <= 10000`), and guaranteed floor (`min_retries`).
    new : U64, U64, U64, U64 -> Try({ window_start_ms : U64, window_ms : U64, retry_ratio_bps : U64, min_retries : U64, requests : U64, retries : U64 }, [InvalidWindow, InvalidRatio])
    new = |now_ms, window_ms, retry_ratio_bps, min_retries| {
        if window_ms == 0 {
            Err(InvalidWindow)
        } else if retry_ratio_bps > bps_scale {
            Err(InvalidRatio)
        } else {
            Ok({
                window_start_ms: now_ms,
                window_ms: window_ms,
                retry_ratio_bps: retry_ratio_bps,
                min_retries: min_retries,
                requests: 0,
                retries: 0,
            })
        }
    }

    ## Roll the window forward if `now_ms >= window_start_ms + window_ms`.
    roll_window : { window_start_ms : U64, window_ms : U64, retry_ratio_bps : U64, min_retries : U64, requests : U64, retries : U64 }, U64 -> { window_start_ms : U64, window_ms : U64, retry_ratio_bps : U64, min_retries : U64, requests : U64, retries : U64 }
    roll_window = |b, now_ms| {
        if now_ms >= b.window_start_ms and now_ms - b.window_start_ms >= b.window_ms {
            {
                window_start_ms: now_ms,
                window_ms: b.window_ms,
                retry_ratio_bps: b.retry_ratio_bps,
                min_retries: b.min_retries,
                requests: 0,
                retries: 0,
            }
        } else {
            b
        }
    }

    ## Maximum retries permitted for the current request count (`max(min_retries, requests * ratio / 10000)`).
    max_retries : { window_start_ms : U64, window_ms : U64, retry_ratio_bps : U64, min_retries : U64, requests : U64, retries : U64 } -> U64
    max_retries = |b| {
        proportional = (b.requests * b.retry_ratio_bps) / bps_scale
        if proportional > b.min_retries {
            proportional
        } else {
            b.min_retries
        }
    }

    ## Remaining retries available in the active window at `now_ms`.
    available_retries : { window_start_ms : U64, window_ms : U64, retry_ratio_bps : U64, min_retries : U64, requests : U64, retries : U64 }, U64 -> U64
    available_retries = |b, now_ms| {
        cur = roll_window(b, now_ms)
        limit = max_retries(cur)
        if cur.retries >= limit {
            0
        } else {
            limit - cur.retries
        }
    }

    ## Record a primary (non-retry) request at `now_ms`.
    record_request : { window_start_ms : U64, window_ms : U64, retry_ratio_bps : U64, min_retries : U64, requests : U64, retries : U64 }, U64 -> { window_start_ms : U64, window_ms : U64, retry_ratio_bps : U64, min_retries : U64, requests : U64, retries : U64 }
    record_request = |b, now_ms| {
        cur = roll_window(b, now_ms)
        {
            window_start_ms: cur.window_start_ms,
            window_ms: cur.window_ms,
            retry_ratio_bps: cur.retry_ratio_bps,
            min_retries: cur.min_retries,
            requests: cur.requests + 1,
            retries: cur.retries,
        }
    }

    ## Attempt to consume one retry token at `now_ms`.
    try_consume_retry : { window_start_ms : U64, window_ms : U64, retry_ratio_bps : U64, min_retries : U64, requests : U64, retries : U64 }, U64 -> Try({ window_start_ms : U64, window_ms : U64, retry_ratio_bps : U64, min_retries : U64, requests : U64, retries : U64 }, [BudgetExhausted])
    try_consume_retry = |b, now_ms| {
        cur = roll_window(b, now_ms)
        if cur.retries >= max_retries(cur) {
            Err(BudgetExhausted)
        } else {
            Ok({
                window_start_ms: cur.window_start_ms,
                window_ms: cur.window_ms,
                retry_ratio_bps: cur.retry_ratio_bps,
                min_retries: cur.min_retries,
                requests: cur.requests,
                retries: cur.retries + 1,
            })
        }
    }

    ## Current retry utilization in basis points (`0..=10000`) relative to `max_retries`.
    utilization_bps : { window_start_ms : U64, window_ms : U64, retry_ratio_bps : U64, min_retries : U64, requests : U64, retries : U64 }, U64 -> U64
    utilization_bps = |b, now_ms| {
        cur = roll_window(b, now_ms)
        limit = max_retries(cur)
        if limit == 0 {
            bps_scale
        } else if cur.retries >= limit {
            bps_scale
        } else {
            (cur.retries * bps_scale) / limit
        }
    }
}

expect RetryBudget.new(0, 0, 2000, 2) == Err(InvalidWindow)
expect RetryBudget.new(0, 10000, 10001, 2) == Err(InvalidRatio)
expect {
    match RetryBudget.new(1000, 10000, 2000, 2) {
        Err(_) => Bool.False
        Ok(b0) => {
            b1 = RetryBudget.record_request(b0, 1100)
            match RetryBudget.try_consume_retry(b1, 1200) {
                Err(_) => Bool.False
                Ok(b2) => {
                    match RetryBudget.try_consume_retry(b2, 1300) {
                        Err(_) => Bool.False
                        Ok(b3) => {
                            exhausted = RetryBudget.try_consume_retry(b3, 1400)
                            rolled = RetryBudget.available_retries(b3, 11000)
                            exhausted == Err(BudgetExhausted)
                                and RetryBudget.utilization_bps(b2, 1250) == 5000
                                and RetryBudget.utilization_bps(b3, 1350) == 10000
                                and rolled == 2
                        }
                    }
                }
            }
        }
    }
}
