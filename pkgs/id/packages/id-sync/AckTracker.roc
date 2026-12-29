## Pure deterministic in-flight send/ack sequence window tracker portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Enforces monotonic outbound sequence numbers, bounded in-flight capacity, and cumulative non-regressing acknowledgments.
AckTracker := {}.{
    Config : {
        max_in_flight : U64,
    }

    State : {
        last_sent : U64,
        last_acked : U64,
    }

    ## Create an ack-window configuration with `max_in_flight > 0`.
    init : U64 -> Try(Config, [InvalidWindow])
    init = |max_in_flight| {
        if max_in_flight == 0 {
            Err(InvalidWindow)
        } else {
            Ok({
                max_in_flight: max_in_flight,
            })
        }
    }

    ## Initial empty sequence window (`last_sent == 0`, `last_acked == 0`).
    empty : State
    empty = {
        last_sent: 0,
        last_acked: 0,
    }

    ## Number of sent sequence numbers not yet cumulatively acknowledged.
    in_flight : State -> U64
    in_flight = |state| {
        if state.last_sent >= state.last_acked {
            state.last_sent - state.last_acked
        } else {
            0
        }
    }

    ## Remaining send slots before the in-flight window is full.
    available_slots : Config, State -> U64
    available_slots = |cfg, state| {
        used = in_flight(state)
        if used >= cfg.max_in_flight {
            0
        } else {
            cfg.max_in_flight - used
        }
    }

    ## True when at least one additional sequence number can be sent.
    can_send : Config, State -> Bool
    can_send = |cfg, state| available_slots(cfg, state) > 0

    ## True when all sent sequence numbers have been acknowledged.
    is_caught_up : State -> Bool
    is_caught_up = |state| state.last_sent == state.last_acked

    ## Record an outbound sequence number `seq`, requiring strict monotonicity and available window capacity.
    record_sent : Config, State, U64 -> Try(State, [NonMonotonicSeq, WindowFull])
    record_sent = |cfg, state, seq| {
        if seq <= state.last_sent {
            Err(NonMonotonicSeq)
        } else if (seq - state.last_acked) > cfg.max_in_flight {
            Err(WindowFull)
        } else {
            Ok({
                last_sent: seq,
                last_acked: state.last_acked,
            })
        }
    }

    ## Record a cumulative acknowledgment `ack`, allowing idempotent repeats while rejecting regressions or unissued sequences.
    record_ack : State, U64 -> Try(State, [AckRegression, AckAheadOfSent])
    record_ack = |state, ack| {
        if ack < state.last_acked {
            Err(AckRegression)
        } else if ack > state.last_sent {
            Err(AckAheadOfSent)
        } else {
            Ok({
                last_sent: state.last_sent,
                last_acked: ack,
            })
        }
    }
}

expect AckTracker.init(0) == Err(InvalidWindow)
expect AckTracker.is_caught_up(AckTracker.empty) == Bool.True
expect {
    match AckTracker.init(2) {
        Ok(cfg) => {
            match AckTracker.record_sent(cfg, AckTracker.empty, 1) {
                Ok(s1) => {
                    match AckTracker.record_sent(cfg, s1, 2) {
                        Ok(s2) => {
                            AckTracker.in_flight(s2) == 2
                                and AckTracker.available_slots(cfg, s2) == 0
                                and AckTracker.can_send(cfg, s2) == Bool.False
                                and AckTracker.record_sent(cfg, s2, 2) == Err(NonMonotonicSeq)
                                and AckTracker.record_sent(cfg, s2, 3) == Err(WindowFull)
                                and AckTracker.record_ack(s2, 3) == Err(AckAheadOfSent)
                                and match AckTracker.record_ack(s2, 2) {
                                    Ok(s3) => {
                                        AckTracker.is_caught_up(s3) == Bool.True
                                            and AckTracker.available_slots(cfg, s3) == 2
                                            and AckTracker.record_ack(s3, 2) == Ok(s3)
                                            and AckTracker.record_ack(s3, 1) == Err(AckRegression)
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
        Err(_) => Bool.False
    }
}
