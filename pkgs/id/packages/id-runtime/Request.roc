## Gate asynchronous replies so only the latest active request can update the model.
Request := {}.{
    State := { ticket : U64, active : Bool }.{}
    Reply := { state : State, accepted : Bool }.{}
    Failure := [Exhausted].{}

    initial : State
    initial = { ticket: 0, active: Bool.False }

    ## True while a request ticket is in flight and awaiting completion.
    is_active : State -> Bool
    is_active = |state| state.active

    ## True when `ticket` is the currently active in-flight request ticket.
    is_pending : State, U64 -> Bool
    is_pending = |state, ticket| state.active and state.ticket == ticket

    ## False once the monotonic ticket counter has reached `U64` max.
    can_begin : State -> Bool
    can_begin = |state| state.ticket < 18446744073709551615

    ## Carry the new ticket on the host command. Never recycle a ticket.
    begin : State -> Try(State, Failure)
    begin = |state| {
        if state.ticket == 18446744073709551615 { Err(Failure.Exhausted) }
        else { Ok({ ticket: state.ticket + 1, active: Bool.True }) }
    }

    ## Both success and failure completions consume the ticket exactly once.
    complete : State, U64 -> Reply
    complete = |state, ticket| {
        accepted = is_pending(state, ticket)
        if accepted { { state: { ..state, active: Bool.False }, accepted } }
        else { { state, accepted } }
    }

    ## Invalidate outstanding work without requiring the host to abort its I/O.
    cancel : State -> State
    cancel = |state| { ..state, active: Bool.False }
}

expect !Request.is_active(Request.initial)
    and !Request.is_pending(Request.initial, 0)
    and Request.can_begin(Request.initial)

expect match Request.begin(Request.initial) {
    Err(_) => Bool.False
    Ok(s1) => {
        done = Request.complete(s1, s1.ticket)
        Request.is_active(s1)
            and Request.is_pending(s1, 1)
            and !Request.is_pending(s1, 0)
            and done.accepted
            and !Request.is_active(done.state)
            and !Request.is_pending(done.state, 1)
    }
}

expect {
    exhausted = { ticket: 18446744073709551615, active: Bool.False }
    !Request.can_begin(exhausted)
}
