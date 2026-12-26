## Pure deterministic peer liveness and heartbeat-expiry monitor portable across CLI, desktop, web, Android, and cloud Roc sync hosts.
## Classifies peers into Alive, Suspect, and Dead states from monotonic timestamps without wall-clock or platform dependencies.
PeerHeartbeat := {}.{
    Health : [Alive, Suspect, Dead]

    State : {
        interval_ms : U64,
        suspect_after_ms : U64,
        dead_after_ms : U64,
        last_seen_ms : U64,
        beats : U64,
    }

    ## Initialize a peer heartbeat tracker (`interval_ms > 0`, `suspect_after_ms >= interval_ms`, `dead_after_ms > suspect_after_ms`).
    init : U64, U64, U64, U64 -> Try(State, [InvalidInterval, InvalidThresholds])
    init = |interval_ms, suspect_after_ms, dead_after_ms, started_ms| {
        if interval_ms == 0 {
            Err(InvalidInterval)
        } else if suspect_after_ms < interval_ms or dead_after_ms <= suspect_after_ms {
            Err(InvalidThresholds)
        } else {
            Ok({
                interval_ms: interval_ms,
                suspect_after_ms: suspect_after_ms,
                dead_after_ms: dead_after_ms,
                last_seen_ms: started_ms,
                beats: 0,
            })
        }
    }

    ## Record a verified peer heartbeat at `now_ms`, preserving monotonicity if `now_ms < last_seen_ms`.
    record_beat : State, U64 -> State
    record_beat = |state, now_ms| {
        next_seen = if now_ms > state.last_seen_ms { now_ms } else { state.last_seen_ms }
        {
            interval_ms: state.interval_ms,
            suspect_after_ms: state.suspect_after_ms,
            dead_after_ms: state.dead_after_ms,
            last_seen_ms: next_seen,
            beats: state.beats + 1,
        }
    }

    ## Elapsed milliseconds since the last recorded heartbeat (clamped at `0` on clock skew).
    age_ms : State, U64 -> U64
    age_ms = |state, now_ms| {
        if now_ms <= state.last_seen_ms {
            0
        } else {
            now_ms - state.last_seen_ms
        }
    }

    ## Classify peer health at `now_ms` into `Alive`, `Suspect`, or `Dead`.
    status_at : State, U64 -> Health
    status_at = |state, now_ms| {
        age = age_ms(state, now_ms)
        if age >= state.dead_after_ms {
            Dead
        } else if age >= state.suspect_after_ms {
            Suspect
        } else {
            Alive
        }
    }

    ## Number of complete heartbeat intervals missed at `now_ms`.
    missed_intervals : State, U64 -> U64
    missed_intervals = |state, now_ms| age_ms(state, now_ms) // state.interval_ms

    ## Remaining milliseconds before the peer transitions to `Dead` (saturates at `0`).
    time_until_dead : State, U64 -> U64
    time_until_dead = |state, now_ms| {
        age = age_ms(state, now_ms)
        if age >= state.dead_after_ms {
            0
        } else {
            state.dead_after_ms - age
        }
    }
}

expect PeerHeartbeat.init(0, 1000, 3000, 0) == Err(InvalidInterval)
expect PeerHeartbeat.init(1000, 500, 3000, 0) == Err(InvalidThresholds)
expect PeerHeartbeat.init(1000, 3000, 3000, 0) == Err(InvalidThresholds)

expect {
    match PeerHeartbeat.init(1000, 2000, 5000, 10000) {
        Ok(h0) => {
            h1 = PeerHeartbeat.record_beat(h0, 11000)
            PeerHeartbeat.status_at(h1, 10500) == Alive
                and PeerHeartbeat.status_at(h1, 12999) == Alive
                and PeerHeartbeat.status_at(h1, 13000) == Suspect
                and PeerHeartbeat.status_at(h1, 15999) == Suspect
                and PeerHeartbeat.status_at(h1, 16000) == Dead
                and PeerHeartbeat.missed_intervals(h1, 14500) == 3
                and PeerHeartbeat.time_until_dead(h1, 13500) == 2500
                and PeerHeartbeat.time_until_dead(h1, 17000) == 0
                and h1.beats == 1
        }
        Err(_) => Bool.False
    }
}
