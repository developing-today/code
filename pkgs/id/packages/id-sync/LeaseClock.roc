## Pure deterministic sync lease and freshness tracker portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks peer sync leases, renewal windows, and checkpoint lag using explicit `now_ms` timestamps.
LeaseClock := {}.{
    State := {
        acquired_at_ms : U64,
        ttl_ms : U64,
        renew_before_ms : U64,
        last_sync_ms : U64,
    }.{}

    ## Create a sync lease starting at `now_ms` with `ttl_ms > 0` and `renew_before_ms <= ttl_ms`.
    init : U64, U64, U64 -> Try(State, [InvalidTtl, InvalidRenewWindow])
    init = |ttl_ms, renew_before_ms, now_ms| {
        if ttl_ms == 0 {
            Err(InvalidTtl)
        } else if renew_before_ms > ttl_ms {
            Err(InvalidRenewWindow)
        } else {
            Ok({
                acquired_at_ms: now_ms,
                ttl_ms: ttl_ms,
                renew_before_ms: renew_before_ms,
                last_sync_ms: now_ms,
            })
        }
    }

    ## Expiration timestamp in milliseconds.
    expires_at_ms : State -> U64
    expires_at_ms = |state| state.acquired_at_ms + state.ttl_ms

    ## Remaining lease lifetime in milliseconds (`0` once expired).
    remaining_ms : State, U64 -> U64
    remaining_ms = |state, now_ms| {
        exp = expires_at_ms(state)
        if now_ms >= exp { 0 } else { exp - now_ms }
    }

    ## True when the lease has reached or passed its expiration timestamp.
    is_expired : State, U64 -> Bool
    is_expired = |state, now_ms| now_ms >= expires_at_ms(state)

    ## True when the lease is still active (or expired) and within its proactive renewal window.
    needs_renewal : State, U64 -> Bool
    needs_renewal = |state, now_ms| remaining_ms(state, now_ms) <= state.renew_before_ms

    ## Elapsed milliseconds since `last_sync_ms` (`0` on backward clock skew).
    sync_lag_ms : State, U64 -> U64
    sync_lag_ms = |state, now_ms| {
        if now_ms <= state.last_sync_ms { 0 } else { now_ms - state.last_sync_ms }
    }

    ## Renew the lease at `now_ms` (preserving `last_sync_ms`).
    renew : State, U64 -> State
    renew = |state, now_ms| {
        {
            acquired_at_ms: now_ms,
            ttl_ms: state.ttl_ms,
            renew_before_ms: state.renew_before_ms,
            last_sync_ms: state.last_sync_ms,
        }
    }

    ## Record a successful sync checkpoint at `now_ms` (monotonic with respect to `last_sync_ms`).
    mark_synced : State, U64 -> State
    mark_synced = |state, now_ms| {
        next_sync = if now_ms > state.last_sync_ms { now_ms } else { state.last_sync_ms }
        {
            acquired_at_ms: state.acquired_at_ms,
            ttl_ms: state.ttl_ms,
            renew_before_ms: state.renew_before_ms,
            last_sync_ms: next_sync,
        }
    }

    ## Classify overall peer sync lease health given `max_lag_ms`.
    health : State, U64, U64 -> [Healthy, RenewSoon, Stale, Expired]
    health = |state, now_ms, max_lag_ms| {
        if is_expired(state, now_ms) {
            Expired
        } else if sync_lag_ms(state, now_ms) > max_lag_ms {
            Stale
        } else if needs_renewal(state, now_ms) {
            RenewSoon
        } else {
            Healthy
        }
    }
}

expect LeaseClock.init(0, 1000, 0) == Err(InvalidTtl)
expect LeaseClock.init(5000, 6000, 0) == Err(InvalidRenewWindow)
expect LeaseClock.init(10_000, 2_000, 1_000) == Ok({ acquired_at_ms: 1_000, ttl_ms: 10_000, renew_before_ms: 2_000, last_sync_ms: 1_000 })
expect LeaseClock.expires_at_ms({ acquired_at_ms: 1_000, ttl_ms: 10_000, renew_before_ms: 2_000, last_sync_ms: 1_000 }) == 11_000
expect LeaseClock.remaining_ms({ acquired_at_ms: 1_000, ttl_ms: 10_000, renew_before_ms: 2_000, last_sync_ms: 1_000 }, 4_000) == 7_000
expect LeaseClock.remaining_ms({ acquired_at_ms: 1_000, ttl_ms: 10_000, renew_before_ms: 2_000, last_sync_ms: 1_000 }, 12_000) == 0
expect LeaseClock.is_expired({ acquired_at_ms: 1_000, ttl_ms: 10_000, renew_before_ms: 2_000, last_sync_ms: 1_000 }, 11_000) == Bool.true
expect LeaseClock.needs_renewal({ acquired_at_ms: 1_000, ttl_ms: 10_000, renew_before_ms: 2_000, last_sync_ms: 1_000 }, 9_500) == Bool.true
expect LeaseClock.needs_renewal({ acquired_at_ms: 1_000, ttl_ms: 10_000, renew_before_ms: 2_000, last_sync_ms: 1_000 }, 5_000) == Bool.false
expect LeaseClock.sync_lag_ms({ acquired_at_ms: 1_000, ttl_ms: 10_000, renew_before_ms: 2_000, last_sync_ms: 3_000 }, 2_000) == 0
expect LeaseClock.mark_synced({ acquired_at_ms: 1_000, ttl_ms: 10_000, renew_before_ms: 2_000, last_sync_ms: 3_000 }, 6_000).last_sync_ms == 6_000
expect LeaseClock.health({ acquired_at_ms: 0, ttl_ms: 10_000, renew_before_ms: 2_000, last_sync_ms: 0 }, 3_000, 5_000) == Healthy
expect LeaseClock.health({ acquired_at_ms: 0, ttl_ms: 10_000, renew_before_ms: 2_000, last_sync_ms: 7_000 }, 8_500, 5_000) == RenewSoon
expect LeaseClock.health({ acquired_at_ms: 0, ttl_ms: 10_000, renew_before_ms: 2_000, last_sync_ms: 0 }, 6_000, 5_000) == Stale
expect LeaseClock.health({ acquired_at_ms: 0, ttl_ms: 10_000, renew_before_ms: 2_000, last_sync_ms: 9_000 }, 10_000, 5_000) == Expired
