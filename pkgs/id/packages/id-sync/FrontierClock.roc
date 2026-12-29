## Pure deterministic two-peer replication frontier portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks local head, remote head, and mutually acknowledged sequence numbers to compute replication lag and safe GC floors.
FrontierClock := {}.{
    State : {
        local_seq : U64,
        remote_seq : U64,
        acked_seq : U64,
    }

    ## Create a frontier with `acked_seq <= local_seq` and `acked_seq <= remote_seq`.
    init : U64, U64, U64 -> Try(State, [InvalidFrontier])
    init = |local_seq, remote_seq, acked_seq| {
        if acked_seq > local_seq or acked_seq > remote_seq {
            Err(InvalidFrontier)
        } else {
            Ok({
                local_seq: local_seq,
                remote_seq: remote_seq,
                acked_seq: acked_seq,
            })
        }
    }

    ## Unacknowledged local events not yet confirmed by the remote peer.
    unacked_local : State -> U64
    unacked_local = |state| {
        if state.local_seq <= state.acked_seq { 0 } else { state.local_seq - state.acked_seq }
    }

    ## Unacknowledged remote events ahead of `acked_seq`.
    remote_lag : State -> U64
    remote_lag = |state| {
        if state.remote_seq <= state.acked_seq { 0 } else { state.remote_seq - state.acked_seq }
    }

    ## Highest sequence number safely reclaimable (equals `acked_seq`).
    gc_floor : State -> U64
    gc_floor = |state| state.acked_seq

    ## True when both peers are fully caught up with `acked_seq`.
    is_converged : State -> Bool
    is_converged = |state| state.local_seq == state.acked_seq and state.remote_seq == state.acked_seq

    ## Advance `local_seq` monotonically; rejects regression below current `local_seq`.
    advance_local : State, U64 -> Try(State, [Regression])
    advance_local = |state, next_local| {
        if next_local < state.local_seq {
            Err(Regression)
        } else {
            Ok({
                local_seq: next_local,
                remote_seq: state.remote_seq,
                acked_seq: state.acked_seq,
            })
        }
    }

    ## Advance `remote_seq` monotonically; rejects regression below current `remote_seq`.
    advance_remote : State, U64 -> Try(State, [Regression])
    advance_remote = |state, next_remote| {
        if next_remote < state.remote_seq {
            Err(Regression)
        } else {
            Ok({
                local_seq: state.local_seq,
                remote_seq: next_remote,
                acked_seq: state.acked_seq,
            })
        }
    }

    ## Advance `acked_seq` up to `min(local_seq, remote_seq)`, rejecting regressions or overshoot.
    acknowledge : State, U64 -> Try(State, [Regression, AheadOfPeer])
    acknowledge = |state, next_acked| {
        if next_acked < state.acked_seq {
            Err(Regression)
        } else if next_acked > state.local_seq or next_acked > state.remote_seq {
            Err(AheadOfPeer)
        } else {
            Ok({
                local_seq: state.local_seq,
                remote_seq: state.remote_seq,
                acked_seq: next_acked,
            })
        }
    }
}

expect FrontierClock.init(5, 8, 6) == Err(InvalidFrontier)
expect {
    match FrontierClock.init(10, 10, 10) {
        Ok(f0) => {
            match FrontierClock.advance_local(f0, 14) {
                Ok(f1) => {
                    match FrontierClock.advance_remote(f1, 12) {
                        Ok(f2) => {
                            overshoot = FrontierClock.acknowledge(f2, 13) == Err(AheadOfPeer)
                            reg = FrontierClock.advance_local(f2, 13) == Err(Regression)
                            ack_ok = match FrontierClock.acknowledge(f2, 12) {
                                Ok(f3) => {
                                    FrontierClock.gc_floor(f3) == 12
                                        and FrontierClock.unacked_local(f3) == 2
                                        and FrontierClock.remote_lag(f3) == 0
                                        and FrontierClock.is_converged(f3) == Bool.False
                                }
                                Err(_) => Bool.False
                            }
                            FrontierClock.is_converged(f0) == Bool.True
                                and FrontierClock.unacked_local(f2) == 4
                                and FrontierClock.remote_lag(f2) == 2
                                and overshoot
                                and reg
                                and ack_ok
                        }
                        Err(_) => Bool.False
                    }
                }
                Err(_) => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}
