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

    ## True when a request is currently in flight.
    is_active : State -> Bool
    is_active = |state| state.active

    ## True when `ticket` matches the currently active in-flight request.
    is_current : State, U64 -> Bool
    is_current = |state, ticket| state.active and state.ticket == ticket

    ## Most recently issued ticket number (0 before the first begin).
    current_ticket : State -> U64
    current_ticket = |state| state.ticket
}

expect !Request.is_active(Request.initial) and Request.current_ticket(Request.initial) == 0

expect match Request.begin(Request.initial) {
    Ok(s1) => {
        reply = Request.complete(s1, 1)
        stale = Request.complete(reply.state, 1)
        Request.is_active(s1) and
        Request.is_current(s1, 1) and
        !Request.is_current(s1, 2) and
        reply.accepted and
        !Request.is_active(reply.state) and
        !stale.accepted
    }
    Err(_) => Bool.False
}

expect match Request.begin(Request.initial) {
    Ok(s1) => {
        cancelled = Request.cancel(s1)
        !Request.is_active(cancelled) and !Request.is_current(cancelled, 1)
    }
    Err(_) => Bool.False
    ## True when a request ticket is currently in flight.
    is_active : State -> Bool
    is_active = |state| state.active

    ## True when no request is currently in flight.
    is_idle : State -> Bool
    is_idle = |state| !state.active

    ## Most recently issued ticket number (0 before the first `begin`).
    current_ticket : State -> U64
    current_ticket = |state| state.ticket

    ## True if `ticket` would currently be accepted by `complete`.
    matches_ticket : State, U64 -> Bool
    matches_ticket = |state, ticket| state.active and state.ticket == ticket

    ## True if `begin` can issue another non-recycled ticket without exhausting U64.
    can_begin : State -> Bool
    can_begin = |state| state.ticket < 18446744073709551615
}

expect {
    Request.is_idle(Request.initial)
        and !Request.is_active(Request.initial)
        and Request.current_ticket(Request.initial) == 0
        and !Request.matches_ticket(Request.initial, 0)
        and Request.can_begin(Request.initial)
}

expect match Request.begin(Request.initial) {
    Err(_) => Bool.False
    Ok(s1) => {
        done = Request.complete(s1, 1)
        Request.is_active(s1)
            and Request.current_ticket(s1) == 1
            and Request.matches_ticket(s1, 1)
            and !Request.matches_ticket(s1, 2)
            and done.accepted
            and Request.is_idle(done.state)
            and !Request.matches_ticket(done.state, 1)
    }
}

expect {
    exhausted = { ticket: 18446744073709551615, active: Bool.False }
    !Request.can_begin(exhausted)
}
expect Request.is_exhausted({ ticket: 18446744073709551615, active: Bool.False })
expect Request.remaining_tickets({ ticket: 18446744073709551615, active: Bool.False }) == 0
expect Request.next_ticket({ ticket: 18446744073709551615, active: Bool.False }) == Err(Request.Failure.Exhausted)
