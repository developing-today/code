## Pure deterministic linear warmup ramp calculator portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Computes gradual capacity limits from `min_limit` to `max_limit` over `duration_ms` without floating-point drift.
WarmupRamp := {}.{
    Config : {
        start_ms : U64,
        duration_ms : U64,
        min_limit : U64,
        max_limit : U64,
    }

    ## Create a warmup ramp with `duration_ms > 0` and `max_limit >= min_limit`.
    init : U64, U64, U64, U64 -> Try(Config, [InvalidConfig])
    init = |start_ms, duration_ms, min_limit, max_limit| {
        if duration_ms == 0 or max_limit < min_limit {
            Err(InvalidConfig)
        } else {
            Ok({
                start_ms: start_ms,
                duration_ms: duration_ms,
                min_limit: min_limit,
                max_limit: max_limit,
            })
        }
    }

    ## Clamped elapsed milliseconds since `start_ms` (`0..duration_ms`).
    elapsed : Config, U64 -> U64
    elapsed = |cfg, now_ms| {
        if now_ms <= cfg.start_ms {
            0
        } else {
            delta = now_ms - cfg.start_ms
            if delta >= cfg.duration_ms { cfg.duration_ms } else { delta }
        }
    }

    ## Remaining warmup milliseconds until full capacity.
    remaining : Config, U64 -> U64
    remaining = |cfg, now_ms| cfg.duration_ms - elapsed(cfg, now_ms)

    ## True once the warmup window has fully elapsed.
    is_complete : Config, U64 -> Bool
    is_complete = |cfg, now_ms| elapsed(cfg, now_ms) >= cfg.duration_ms

    ## Completion progress in basis points (`0..10000`).
    progress_bps : Config, U64 -> U64
    progress_bps = |cfg, now_ms| (elapsed(cfg, now_ms) * 10000) // cfg.duration_ms

    ## Current active limit at `now_ms`, linearly interpolated between `min_limit` and `max_limit`.
    current_limit : Config, U64 -> U64
    current_limit = |cfg, now_ms| {
        span = cfg.max_limit - cfg.min_limit
        cfg.min_limit + ((span * elapsed(cfg, now_ms)) // cfg.duration_ms)
    }
}

expect WarmupRamp.init(0, 0, 10, 100) == Err(InvalidConfig)
expect WarmupRamp.init(0, 1000, 50, 10) == Err(InvalidConfig)
expect {
    match WarmupRamp.init(1000, 4000, 20, 100) {
        Ok(cfg) => {
            WarmupRamp.elapsed(cfg, 500) == 0
                and WarmupRamp.remaining(cfg, 500) == 4000
                and WarmupRamp.is_complete(cfg, 500) == Bool.False
                and WarmupRamp.progress_bps(cfg, 500) == 0
                and WarmupRamp.current_limit(cfg, 500) == 20
                and WarmupRamp.elapsed(cfg, 2000) == 1000
                and WarmupRamp.remaining(cfg, 2000) == 3000
                and WarmupRamp.progress_bps(cfg, 2000) == 2500
                and WarmupRamp.current_limit(cfg, 2000) == 40
                and WarmupRamp.elapsed(cfg, 5000) == 4000
                and WarmupRamp.remaining(cfg, 5000) == 0
                and WarmupRamp.is_complete(cfg, 5000) == Bool.True
                and WarmupRamp.progress_bps(cfg, 5000) == 10000
                and WarmupRamp.current_limit(cfg, 5000) == 100
                and WarmupRamp.current_limit(cfg, 9000) == 100
        }
        Err(_) => Bool.False
    }
}
