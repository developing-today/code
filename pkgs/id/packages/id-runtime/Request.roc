## Gate asynchronous replies so only the latest active request can update the model.
Request := {}.{
    State := { ticket : U64, active : Bool }.{}
    Reply := { state : State, accepted : Bool }.{}
    Failure := [Exhausted].{}

    initial : State
    initial = { ticket: 0, active: Bool.False }

    ## Carry the new ticket on the host command. Never recycle a ticket.
    begin : State -> Try(State, Failure)
    begin = |state| {
        if state.ticket == 18446744073709551615 { Err(Failure.Exhausted) }
        else { Ok({ ticket: state.ticket + 1, active: Bool.True }) }
    }

    ## Both success and failure completions consume the ticket exactly once.
    complete : State, U64 -> Reply
    complete = |state, ticket| {
        accepted = state.active and state.ticket == ticket
        if accepted { { state: { ..state, active: Bool.False }, accepted } }
        else { { state, accepted } }
    }

    ## Invalidate outstanding work without requiring the host to abort its I/O.
    cancel : State -> State
    cancel = |state| { ..state, active: Bool.False }

    ## Whether a request is currently in flight.
    is_active : State -> Bool
    is_active = |state| state.active

    ## Whether no request is currently in flight.
    is_idle : State -> Bool
    is_idle = |state| !state.active

    ## Most recently issued ticket (`0` before the first `begin`).
    current_ticket : State -> U64
    current_ticket = |state| state.ticket

    ## Whether a reply carrying `ticket` would currently be accepted without consuming it.
    matches : State, U64 -> Bool
    matches = |state, ticket| state.active and state.ticket == ticket

    ## Whether `begin` can issue another ticket without exhausting the `U64` counter.
    can_begin : State -> Bool
    can_begin = |state| state.ticket < 18446744073709551615
}

expect Request.is_idle(Request.initial) and !Request.is_active(Request.initial)
expect Request.current_ticket(Request.initial) == 0
expect Request.can_begin(Request.initial)
expect !Request.matches(Request.initial, 0)
expect match Request.begin(Request.initial) {
    Ok(started) =>
        Request.is_active(started)
            and !Request.is_idle(started)
            and Request.current_ticket(started) == 1
            and Request.matches(started, 1)
            and !Request.matches(started, 2)
            and Request.is_idle(Request.cancel(started))
            and !Request.matches(Request.cancel(started), 1)
    Err(_) => Bool.False
}
expect !Request.can_begin({ ticket: 18446744073709551615, active: Bool.False })
