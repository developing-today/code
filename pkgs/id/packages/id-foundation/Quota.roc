## Pure deterministic resource quota and warning/critical threshold tracker portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Uses integer basis points (`0..10_000`) for utilization thresholds to eliminate floating-point drift across targets.
Quota := {}.{
    State := {
        used : U64,
        limit : U64,
        warn_bps : U64,
        crit_bps : U64,
    }.{}

    ## Create a quota with `limit > 0` and ordered thresholds (`warn_bps <= crit_bps <= 10_000`).
    init : U64, U64, U64 -> Try(State, [InvalidLimit, InvalidThresholds])
    init = |limit, warn_bps, crit_bps| {
        if limit == 0 {
            Err(InvalidLimit)
        } else if warn_bps > crit_bps || crit_bps > 10_000 {
            Err(InvalidThresholds)
        } else {
            Ok({ used: 0, limit: limit, warn_bps: warn_bps, crit_bps: crit_bps })
        }
    }

    ## Remaining capacity (`0` when used >= limit).
    remaining : State -> U64
    remaining = |state| {
        if state.used >= state.limit { 0 } else { state.limit - state.used }
    }

    ## Units above limit (`0` when within limit).
    overage : State -> U64
    overage = |state| {
        if state.used > state.limit { state.used - state.limit } else { 0 }
    }

    ## True when no remaining capacity is available.
    is_exhausted : State -> Bool
    is_exhausted = |state| state.used >= state.limit

    ## Consume `amount` units if it fits within `limit`; returns `Err(QuotaExceeded)` otherwise.
    try_consume : State, U64 -> Try(State, [QuotaExceeded])
    try_consume = |state, amount| {
        if amount > remaining(state) {
            Err(QuotaExceeded)
        } else {
            Ok({
                used: state.used + amount,
                limit: state.limit,
                warn_bps: state.warn_bps,
                crit_bps: state.crit_bps,
            })
        }
    }

    ## Release `amount` units, saturating at `0`.
    release : State, U64 -> State
    release = |state, amount| {
        next_used = if amount >= state.used { 0 } else { state.used - amount }
        {
            used: next_used,
            limit: state.limit,
            warn_bps: state.warn_bps,
            crit_bps: state.crit_bps,
        }
    }

    ## Utilization in basis points (`0..10_000`, capped at `10_000` if `used >= limit`).
    usage_bps : State -> U64
    usage_bps = |state| {
        if state.limit == 0 || state.used >= state.limit {
            10_000
        } else {
            (state.used * 10_000) // state.limit
        }
    }

    ## Classify current utilization against configured warning/critical thresholds.
    threshold_state : State -> [Normal, Warning, Critical, Exceeded]
    threshold_state = |state| {
        if state.used > state.limit {
            Exceeded
        } else {
            bps = usage_bps(state)
            if bps >= state.crit_bps {
                Critical
            } else if bps >= state.warn_bps {
                Warning
            } else {
                Normal
            }
        }
    }

    ## Compact usage string (e.g. `"250 / 1000"`).
    format_usage : State -> Str
    format_usage = |state| {
        Str.join_with([state.used.to_str(), "/", state.limit.to_str()], " ")
    }
}

expect Quota.init(0, 7_500, 9_000) == Err(InvalidLimit)
expect Quota.init(1000, 9_500, 9_000) == Err(InvalidThresholds)
expect Quota.init(1000, 7_500, 10_001) == Err(InvalidThresholds)
expect Quota.init(1000, 7_500, 9_000) == Ok({ used: 0, limit: 1000, warn_bps: 7_500, crit_bps: 9_000 })
expect Quota.remaining({ used: 300, limit: 1000, warn_bps: 7_500, crit_bps: 9_000 }) == 700
expect Quota.overage({ used: 1250, limit: 1000, warn_bps: 7_500, crit_bps: 9_000 }) == 250
expect Quota.is_exhausted({ used: 1000, limit: 1000, warn_bps: 7_500, crit_bps: 9_000 }) == Bool.true
expect Quota.try_consume({ used: 800, limit: 1000, warn_bps: 7_500, crit_bps: 9_000 }, 200) == Ok({ used: 1000, limit: 1000, warn_bps: 7_500, crit_bps: 9_000 })
expect Quota.try_consume({ used: 800, limit: 1000, warn_bps: 7_500, crit_bps: 9_000 }, 201) == Err(QuotaExceeded)
expect Quota.release({ used: 150, limit: 1000, warn_bps: 7_500, crit_bps: 9_000 }, 500) == { used: 0, limit: 1000, warn_bps: 7_500, crit_bps: 9_000 }
expect Quota.usage_bps({ used: 750, limit: 1000, warn_bps: 7_500, crit_bps: 9_000 }) == 7_500
expect Quota.threshold_state({ used: 500, limit: 1000, warn_bps: 7_500, crit_bps: 9_000 }) == Normal
expect Quota.threshold_state({ used: 750, limit: 1000, warn_bps: 7_500, crit_bps: 9_000 }) == Warning
expect Quota.threshold_state({ used: 950, limit: 1000, warn_bps: 7_500, crit_bps: 9_000 }) == Critical
expect Quota.threshold_state({ used: 1001, limit: 1000, warn_bps: 7_500, crit_bps: 9_000 }) == Exceeded
expect Quota.format_usage({ used: 250, limit: 1000, warn_bps: 7_500, crit_bps: 9_000 }) == "250 / 1000"
