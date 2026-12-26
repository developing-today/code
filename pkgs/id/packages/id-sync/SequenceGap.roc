## Pure deterministic contiguous sequence-number tracker and gap detector portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Distinguishes in-order arrivals, duplicates, and forward sequence gaps so sync consumers know when to trigger backfill.
SequenceGap := {}.{
    State : {
        next_expected : U64,
        accepted_count : U64,
        gap_events : U64,
    }

    ## Initialize a sequence tracker expecting `first_seq` next.
    init : U64 -> State
    init = |first_seq| {
        next_expected: first_seq,
        accepted_count: 0,
        gap_events: 0,
    }

    ## Next contiguous sequence number expected by this tracker.
    next_expected : State -> U64
    next_expected = |state| state.next_expected

    ## True when `seq` is strictly older than `next_expected`.
    is_duplicate : State, U64 -> Bool
    is_duplicate = |state, seq| seq < state.next_expected

    ## True when `seq` matches `next_expected`.
    is_in_order : State, U64 -> Bool
    is_in_order = |state, seq| seq == state.next_expected

    ## Number of missing sequence numbers ahead of `next_expected` (`0` when duplicate or in order).
    gap_size : State, U64 -> U64
    gap_size = |state, seq| {
        if seq > state.next_expected {
            seq - state.next_expected
        } else {
            0
        }
    }

    ## Process an arriving sequence number, advancing on exact match or reporting `Duplicate` / `Gap(missing)`.
    accept : State, U64 -> { state : State, status : [Accepted, Duplicate, Gap(U64)] }
    accept = |state, seq| {
        if seq < state.next_expected {
            { state: state, status: Duplicate }
        } else if seq == state.next_expected {
            {
                state: {
                    next_expected: state.next_expected + 1,
                    accepted_count: state.accepted_count + 1,
                    gap_events: state.gap_events,
                },
                status: Accepted,
            }
        } else {
            {
                state: {
                    next_expected: state.next_expected,
                    accepted_count: state.accepted_count,
                    gap_events: state.gap_events + 1,
                },
                status: Gap(seq - state.next_expected),
            }
        }
    }

    ## Reset the tracker to a fresh starting sequence number.
    reset : U64 -> State
    reset = |first_seq| init(first_seq)
}

expect {
    s0 = SequenceGap.init(10)
    r1 = SequenceGap.accept(s0, 10)
    r2 = SequenceGap.accept(r1.state, 10)
    r3 = SequenceGap.accept(r2.state, 14)
    s4 = SequenceGap.reset(100)
    SequenceGap.is_duplicate(s0, 9) == Bool.True
        and SequenceGap.is_in_order(s0, 10) == Bool.True
        and SequenceGap.gap_size(s0, 13) == 3
        and r1.status == Accepted
        and SequenceGap.next_expected(r1.state) == 11
        and r1.state.accepted_count == 1
        and r2.status == Duplicate
        and r2.state.accepted_count == 1
        and r3.status == Gap(3)
        and r3.state.gap_events == 1
        and SequenceGap.next_expected(r3.state) == 11
        and SequenceGap.next_expected(s4) == 100
        and s4.accepted_count == 0
}
