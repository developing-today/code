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
}

distance : U64, U64 -> U64
distance = |previous, incoming| {
    if incoming >= previous { incoming - previous } else { (65536 - previous) + incoming }
}
