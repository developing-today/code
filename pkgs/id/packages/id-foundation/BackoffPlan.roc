## Pure deterministic bounded exponential backoff planner portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Computes overflow-safe doubling delays capped at `max_delay_ms`, tracks retry budgets, and applies deterministic jitter offsets.
BackoffPlan := {}.{
    Config : {
        base_delay_ms : U64,
        max_delay_ms : U64,
        max_attempts : U64,
    }

    ## Create a backoff config with `base_delay_ms > 0`, `max_delay_ms >= base_delay_ms`, and `max_attempts > 0`.
    init : U64, U64, U64 -> Try(Config, [InvalidBaseDelay, InvalidMaxDelay, InvalidMaxAttempts])
    init = |base_delay_ms, max_delay_ms, max_attempts| {
        if base_delay_ms == 0 {
            Err(InvalidBaseDelay)
        } else if max_delay_ms < base_delay_ms {
            Err(InvalidMaxDelay)
        } else if max_attempts == 0 {
            Err(InvalidMaxAttempts)
        } else {
            Ok({
                base_delay_ms: base_delay_ms,
                max_delay_ms: max_delay_ms,
                max_attempts: max_attempts,
            })
        }
    }

    ## True when `attempt` (0-based) has reached or exceeded `max_attempts`.
    is_exhausted : Config, U64 -> Bool
    is_exhausted = |cfg, attempt| attempt >= cfg.max_attempts

    ## Remaining attempts after `attempt` failures (saturates at `0`).
    remaining_attempts : Config, U64 -> U64
    remaining_attempts = |cfg, attempt| {
        if attempt >= cfg.max_attempts {
            0
        } else {
            cfg.max_attempts - attempt
        }
    }

    ## Saturating exponential delay `min(max_delay_ms, base_delay_ms * 2^attempt)` for 0-based `attempt`.
    delay_for_attempt : Config, U64 -> Try(U64, [Exhausted])
    delay_for_attempt = |cfg, attempt| {
        if attempt >= cfg.max_attempts {
            Err(Exhausted)
        } else {
            Ok(step_delay(cfg.base_delay_ms, cfg.max_delay_ms, attempt))
        }
    }

    ## Apply a deterministic jitter offset in `[0, jitter_span_ms)` to `attempt`'s delay without exceeding `max_delay_ms`.
    delay_with_jitter : Config, U64, U64, U64 -> Try(U64, [Exhausted])
    delay_with_jitter = |cfg, attempt, jitter_span_ms, seed| {
        match delay_for_attempt(cfg, attempt) {
            Err(Exhausted) => Err(Exhausted)
            Ok(base) =>
                if jitter_span_ms == 0 {
                    Ok(base)
                } else {
                    offset = seed % jitter_span_ms
                    headroom = cfg.max_delay_ms - base
                    applied = if offset > headroom { headroom } else { offset }
                    Ok(base + applied)
                }
        }
    }

    step_delay : U64, U64, U64 -> U64
    step_delay = |current, cap, steps_left| {
        if steps_left == 0 or current >= cap {
            if current > cap { cap } else { current }
        } else {
            half_cap = cap // 2
            next = if current > half_cap { cap } else { current * 2 }
            step_delay(next, cap, steps_left - 1)
        }
    }
}

expect BackoffPlan.init(0, 1000, 5) == Err(InvalidBaseDelay)
expect BackoffPlan.init(500, 400, 5) == Err(InvalidMaxDelay)
expect BackoffPlan.init(500, 1000, 0) == Err(InvalidMaxAttempts)

expect {
    match BackoffPlan.init(100, 1000, 6) {
        Ok(cfg) =>
            BackoffPlan.delay_for_attempt(cfg, 0) == Ok(100)
                and BackoffPlan.delay_for_attempt(cfg, 1) == Ok(200)
                and BackoffPlan.delay_for_attempt(cfg, 2) == Ok(400)
                and BackoffPlan.delay_for_attempt(cfg, 3) == Ok(800)
                and BackoffPlan.delay_for_attempt(cfg, 4) == Ok(1000)
                and BackoffPlan.delay_for_attempt(cfg, 5) == Ok(1000)
                and BackoffPlan.delay_for_attempt(cfg, 6) == Err(Exhausted)
                and BackoffPlan.is_exhausted(cfg, 5) == Bool.False
                and BackoffPlan.is_exhausted(cfg, 6) == Bool.True
                and BackoffPlan.remaining_attempts(cfg, 2) == 4
                and BackoffPlan.remaining_attempts(cfg, 9) == 0
        Err(_) => Bool.False
    }
}

expect {
    match BackoffPlan.init(250, 500, 3) {
        Ok(cfg) =>
            BackoffPlan.delay_with_jitter(cfg, 0, 100, 37) == Ok(287)
                and BackoffPlan.delay_with_jitter(cfg, 1, 100, 37) == Ok(500)
                and BackoffPlan.delay_with_jitter(cfg, 0, 0, 99) == Ok(250)
        Err(_) => Bool.False
    }
}
