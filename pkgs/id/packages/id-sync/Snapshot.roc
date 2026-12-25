## Pure monotonic snapshot checkpoint tracker, retention policy, and log-compaction floor.
Snapshot := {}.{
    Meta := {
        id : Str,
        sequence : U64,
        byte_size : U64,
        created_at_ms : U64,
    }.{}

    Policy := {
        max_events : U64,
        max_age_ms : U64,
        retain_count : U64,
    }.{}

    ## Create a validated snapshot policy (all three thresholds must be positive).
    policy : U64, U64, U64 -> Try(Policy, [InvalidPolicy])
    policy = |max_events, max_age_ms, retain_count| {
        if max_events == 0 or max_age_ms == 0 or retain_count == 0 {
            Err(InvalidPolicy)
        } else {
            Ok({ max_events, max_age_ms, retain_count })
        }
    }

    ## Record a new snapshot metadata entry, enforcing non-empty ID and strictly monotonic sequence.
    record : List(Meta), Meta -> Try(List(Meta), [EmptyId, ZeroSequence, NonMonotonicSequence])
    record = |history, meta| {
        trimmed_id = Str.trim(meta.id)
        if Str.is_empty(trimmed_id) {
            Err(EmptyId)
        } else if meta.sequence == 0 {
            Err(ZeroSequence)
        } else {
            normalized = {
                id: trimmed_id,
                sequence: meta.sequence,
                byte_size: meta.byte_size,
                created_at_ms: meta.created_at_ms,
            }
            match List.last(history) {
                Err(_) => Ok([normalized])
                Ok(prev) => {
                    if normalized.sequence <= prev.sequence {
                        Err(NonMonotonicSequence)
                    } else {
                        Ok(List.append(history, normalized))
                    }
                }
            }
        }
    }

    ## Most recent recorded snapshot, or `Err(NoSnapshots)`.
    latest : List(Meta) -> Try(Meta, [NoSnapshots])
    latest = |history| {
        match List.last(history) {
            Ok(meta) => Ok(meta)
            Err(_) => Err(NoSnapshots)
        }
    }

    ## Sequence number of the latest snapshot (`0` when no snapshots exist).
    latest_sequence : List(Meta) -> U64
    latest_sequence = |history| {
        match List.last(history) {
            Ok(meta) => meta.sequence
            Err(_) => 0
        }
    }

    ## Number of events applied after the latest snapshot (`0` if `head_seq <= latest_sequence`).
    lag_since_last : List(Meta), U64 -> U64
    lag_since_last = |history, head_seq| {
        base = latest_sequence(history)
        if head_seq > base { head_seq - base } else { 0 }
    }

    ## True when a new snapshot should be taken under `pol` given current `head_seq` and `now_ms`.
    should_snapshot : List(Meta), Policy, U64, U64 -> Bool
    should_snapshot = |history, pol, head_seq, now_ms| {
        if head_seq == 0 {
            Bool.False
        } else {
            match List.last(history) {
                Err(_) => head_seq >= pol.max_events
                Ok(prev) => {
                    events_since = if head_seq > prev.sequence { head_seq - prev.sequence } else { 0 }
                    age_ms = if now_ms > prev.created_at_ms { now_ms - prev.created_at_ms } else { 0 }
                    events_since >= pol.max_events or (events_since > 0 and age_ms >= pol.max_age_ms)
                }
            }
        }
    }

    ## Retain only the newest `retain_count` snapshots (returns empty list when `retain_count == 0`).
    retain_latest : List(Meta), U64 -> List(Meta)
    retain_latest = |history, retain_count| {
        total = List.len(history)
        if retain_count == 0 {
            []
        } else if total <= retain_count {
            history
        } else {
            List.drop_first(history, total - retain_count)
        }
    }

    ## Safe log compaction floor: the minimum of the latest snapshot sequence and `peer_floor`.
    can_compact_through : List(Meta), U64 -> U64
    can_compact_through = |history, peer_floor| {
        snap_seq = latest_sequence(history)
        if snap_seq < peer_floor { snap_seq } else { peer_floor }
    }

    ## Total stored bytes across all retained snapshots (saturating on `U64` overflow).
    total_bytes : List(Meta) -> U64
    total_bytes = |history| {
        u64_max = 18446744073709551615
        List.walk(history, 0, |acc, m| {
            if acc > u64_max - m.byte_size { u64_max } else { acc + m.byte_size }
        })
    }
}

expect Snapshot.policy(0, 1000, 2) == Err(InvalidPolicy)
expect Snapshot.latest([]) == Err(NoSnapshots)
expect Snapshot.latest_sequence([]) == 0
expect {
    match Snapshot.policy(100, 60000, 2) {
        Err(_) => Bool.False
        Ok(pol) => {
            s1_meta = { id: "snap-1", sequence: 100, byte_size: 4096, created_at_ms: 1000 }
            s2_meta = { id: "snap-2", sequence: 250, byte_size: 8192, created_at_ms: 50000 }
            s3_meta = { id: "snap-3", sequence: 310, byte_size: 2048, created_at_ms: 120000 }
            match Snapshot.record([], s1_meta) {
                Err(_) => Bool.False
                Ok(h1) => {
                    dup_err = Snapshot.record(h1, { id: "dup", sequence: 100, byte_size: 1, created_at_ms: 2000 })
                    match Snapshot.record(h1, s2_meta) {
                        Err(_) => Bool.False
                        Ok(h2) => {
                            match Snapshot.record(h2, s3_meta) {
                                Err(_) => Bool.False
                                Ok(h3) => {
                                    retained = Snapshot.retain_latest(h3, pol.retain_count)
                                    dup_err == Err(NonMonotonicSequence)
                                        and Snapshot.lag_since_last(h1, 140) == 40
                                        and Snapshot.should_snapshot(h1, pol, 140, 61000) == Bool.True
                                        and Snapshot.should_snapshot(h1, pol, 100, 99999) == Bool.False
                                        and Snapshot.should_snapshot(h1, pol, 200, 2000) == Bool.True
                                        and Snapshot.can_compact_through(h3, 280) == 280
                                        and Snapshot.can_compact_through(h3, 500) == 310
                                        and List.len(retained) == 2
                                        and Snapshot.total_bytes(retained) == 10240
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
