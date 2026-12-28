## Pure deterministic liveness and heartbeat watchdog portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks heartbeat intervals, grace timeouts, staleness, and missed-beat counts using explicit `now_ms` clocks.
HeartbeatWatch := {}.{
    State : {
        interval_ms : U64,
        timeout_ms : U64,
        last_beat_ms : U64,
        beat_count : U64,
    }

    ## Initialize a heartbeat watch at `started_at_ms` (`interval_ms > 0`, `timeout_ms >= interval_ms`).
    init : U64, U64, U64 -> Try(State, [InvalidConfig])
    init = |interval_ms, timeout_ms, started_at_ms| {
        if interval_ms == 0 or timeout_ms < interval_ms {
            Err(InvalidConfig)
        } else {
            Ok({
                interval_ms: interval_ms,
                timeout_ms: timeout_ms,
                last_beat_ms: started_at_ms,
                beat_count: 0,
            })
        }
    }

    ## Record a heartbeat at `now_ms` (monotonic clamp preserves `last_beat_ms` if `now_ms` lags).
    beat : State, U64 -> State
    beat = |state, now_ms| {
        next_beat = if now_ms > state.last_beat_ms { now_ms } else { state.last_beat_ms }
        {
            interval_ms: state.interval_ms,
            timeout_ms: state.timeout_ms,
            last_beat_ms: next_beat,
            beat_count: state.beat_count + 1,
        }
    }

    ## Elapsed milliseconds since the last recorded heartbeat (0 if `now_ms <= last_beat_ms`).
    elapsed_since_beat : State, U64 -> U64
    elapsed_since_beat = |state, now_ms| {
        if now_ms <= state.last_beat_ms { 0 } else { now_ms - state.last_beat_ms }
    }

    ## True while elapsed time since the last beat is strictly below `timeout_ms`.
    is_alive_at : State, U64 -> Bool
    is_alive_at = |state, now_ms| elapsed_since_beat(state, now_ms) < state.timeout_ms

    ## True once `timeout_ms` or more has elapsed without a heartbeat.
    is_stale_at : State, U64 -> Bool
    is_stale_at = |state, now_ms| elapsed_since_beat(state, now_ms) >= state.timeout_ms

    ## Remaining milliseconds before the watch becomes stale (0 if already stale).
    remaining_ttl_ms : State, U64 -> U64
    remaining_ttl_ms = |state, now_ms| {
        elapsed = elapsed_since_beat(state, now_ms)
        if elapsed >= state.timeout_ms { 0 } else { state.timeout_ms - elapsed }
    }

    ## Whole heartbeat intervals elapsed without a beat.
    missed_intervals : State, U64 -> U64
    missed_intervals = |state, now_ms| elapsed_since_beat(state, now_ms) // state.interval_ms

    ## Classify a peer at `now_ms`: `Alive` before a whole interval passes without a beat,
    ## `Suspect` once one has but the timeout has not, and `Dead` from the timeout on.
    health_at : State, U64 -> [Alive, Suspect, Dead]
    health_at = |state, now_ms| {
        elapsed = elapsed_since_beat(state, now_ms)
        if elapsed >= state.timeout_ms {
            Dead
        } else if elapsed >= state.interval_ms {
            Suspect
        } else {
            Alive
        }
    }
}

expect {
    match HeartbeatWatch.init(1_000, 3_000, 0) {
        Ok(w) =>
            HeartbeatWatch.health_at(w, 999) == Alive
                and HeartbeatWatch.health_at(w, 1_000) == Suspect
                and HeartbeatWatch.health_at(w, 2_999) == Suspect
                and HeartbeatWatch.health_at(w, 3_000) == Dead
                and HeartbeatWatch.health_at(HeartbeatWatch.beat(w, 2_500), 3_000) == Alive
        Err(_) => Bool.False
    }
}

expect HeartbeatWatch.init(0, 5_000, 100) == Err(InvalidConfig)
expect HeartbeatWatch.init(5_000, 4_000, 100) == Err(InvalidConfig)
expect {
    match HeartbeatWatch.init(1_000, 3_000, 500) {
        Ok(w0) => {
            w1 = HeartbeatWatch.beat(w0, 1_200)
            w2 = HeartbeatWatch.beat(w1, 1_000)
            HeartbeatWatch.is_alive_at(w0, 3_499) == Bool.True
                and HeartbeatWatch.is_stale_at(w0, 3_500) == Bool.True
                and HeartbeatWatch.remaining_ttl_ms(w0, 2_000) == 1_500
                and HeartbeatWatch.remaining_ttl_ms(w0, 4_000) == 0
                and HeartbeatWatch.missed_intervals(w0, 3_500) == 3
                and w1.beat_count == 1
                and w1.last_beat_ms == 1_200
                and w2.last_beat_ms == 1_200
                and w2.beat_count == 2
                and HeartbeatWatch.is_alive_at(w1, 4_199) == Bool.True
                and HeartbeatWatch.is_stale_at(w1, 4_200) == Bool.True
        }
        Err(_) => Bool.False
    }
}
