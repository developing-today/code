## Accept only fresh 16-bit sequence numbers on a stream of replaceable input or snapshots.
Sequence := {}.{
    State := { known : Bool, latest : U64 }.{}
    Decision := { state : State, accepted : Bool, missed : U64 }.{}

    initial : State
    initial = { known: Bool.False, latest: 0 }

    ## Exactly half a cycle is ambiguous. Reject it in both directions.
    newer : U64, U64 -> Bool
    newer = |previous, incoming| {
        if previous > 65535 or incoming > 65535 { Bool.False }
        else {
            gap = distance(previous, incoming)
            gap > 0 and gap < 32768
        }
    }

    ## Track one cursor per peer, session and channel. The first valid number establishes the baseline.
    receive : State, U64 -> Decision
    receive = |state, incoming| {
        if incoming > 65535 or (state.known and !newer(state.latest, incoming)) {
            { state, accepted: Bool.False, missed: 0 }
        } else {
            missed = if state.known { distance(state.latest, incoming) - 1 } else { 0 }
            { state: { known: Bool.True, latest: incoming }, accepted: Bool.True, missed }
        }
    }

    next : U64 -> Try(U64, [OutOfRange])
    next = |previous| {
        if previous > 65535 { Err(OutOfRange) }
        else if previous == 65535 { Ok(0) }
        else { Ok(previous + 1) }
    }

    ## Signed 16-bit wrapped difference (incoming - previous) in [-32767, +32767].
    ## Rejects out-of-range inputs and the exact half-cycle distance (32768).
    delta : U64, U64 -> Try(I64, [OutOfRange, Ambiguous])
    delta = |previous, incoming| {
        if previous > 65535 or incoming > 65535 {
            Err(OutOfRange)
        } else {
            gap = distance(previous, incoming)
            if gap == 32768 {
                Err(Ambiguous)
            } else if gap < 32768 {
                Ok(U64.to_i64_wrap(gap))
            } else {
                Ok(U64.to_i64_wrap(gap) - 65536)
            }
        }
    }

    ## Advance a valid 16-bit sequence number by an arbitrary step modulo 65536.
    advance_by : U64, U64 -> Try(U64, [OutOfRange])
    advance_by = |previous, steps| {
        if previous > 65535 {
            Err(OutOfRange)
        } else {
            Ok((previous + (steps % 65536)) % 65536)
        }
    }

    ## Return true when the cursor already saw incoming as its latest accepted sequence number.
    is_duplicate : State, U64 -> Bool
    is_duplicate = |state, incoming| state.known and incoming <= 65535 and incoming == state.latest

    ## Return true when a candidate sequence number fits in the 16-bit sequence space [0, 65535].
    is_valid : U64 -> Bool
    is_valid = |seq| seq <= 65535

    ## Return true once the cursor has accepted at least one valid sequence number.
    is_known : State -> Bool
    is_known = |state| state.known

    ## Return the latest accepted sequence number, or Unknown before the baseline is set.
    latest : State -> Try(U64, [Unknown])
    latest = |state| if state.known { Ok(state.latest) } else { Err(Unknown) }

    ## Reset the cursor back to its uninitialized baseline state.
    reset : State -> State
    reset = |_| initial

    ## Return the next contiguous 16-bit sequence number after latest, wrapping 65535 to 0.
    expected_next : State -> Try(U64, [Unknown])
    expected_next = |state| {
        if !state.known { Err(Unknown) }
        else if state.latest == 65535 { Ok(0) }
        else { Ok(state.latest + 1) }
    }
}

distance : U64, U64 -> U64
distance = |previous, incoming| {
    if incoming >= previous { incoming - previous } else { (65536 - previous) + incoming }
}

expect Sequence.is_valid(0) and Sequence.is_valid(65535) and !Sequence.is_valid(65536)

expect !Sequence.is_known(Sequence.initial)

expect match (Sequence.latest(Sequence.initial), Sequence.expected_next(Sequence.initial)) {
    (Err(Unknown), Err(Unknown)) => Bool.True
    _ => Bool.False
}

expect {
    d1 = Sequence.receive(Sequence.initial, 65535)
    d2 = Sequence.receive(d1.state, 0)
    reset_state = Sequence.reset(d2.state)
    d1.accepted
    and d2.accepted
    and d2.missed == 0
    and Sequence.is_known(d1.state)
    and !Sequence.is_known(reset_state)
    and Sequence.is_duplicate(d2.state, 0)
    and match (Sequence.latest(d1.state), Sequence.expected_next(d1.state), Sequence.expected_next(d2.state)) {
        (Ok(65535), Ok(0), Ok(1)) => Bool.True
        _ => Bool.False
    }
}

expect !Sequence.newer(0, 32768) and !Sequence.newer(32768, 0) and Sequence.newer(65530, 5)
