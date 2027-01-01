## Gate asynchronous replies so only the latest active request can update the model.
Request := {}.{
    State := { ticket : U64, active : Bool }.{}
    Reply := { state : State, accepted : Bool }.{}
    Failure := [Exhausted].{
        is_eq : Failure, Failure -> Bool
        is_eq = |a, b| match (a, b) {
            (Exhausted, Exhausted) => Bool.True
        }
    }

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

    ## Whether at least one request ticket has been issued.
    has_started : State -> Bool
    has_started = |state| state.ticket > 0

    ## Whether a reply carrying `ticket` would currently be rejected.
    is_stale : State, U64 -> Bool
    is_stale = |state, ticket| !Request.matches(state, ticket)

    ## Peek the next ticket that `begin` would issue without mutating state.
    next_ticket : State -> Try(U64, Failure)
    next_ticket = |state| {
        if state.ticket == 18446744073709551615 { Err(Failure.Exhausted) }
        else { Ok(state.ticket + 1) }
    }

    ## Number of tickets remaining before the `U64` counter is exhausted.
    remaining_tickets : State -> U64
    remaining_tickets = |state| 18446744073709551615 - state.ticket

    ## Whether the ticket counter has reached `U64` max and can no longer `begin`.
    is_exhausted : State -> Bool
    is_exhausted = |state| state.ticket == 18446744073709551615

    ## Whether a previously issued `ticket` has been superseded by a newer `begin`.
    is_superseded : State, U64 -> Bool
    is_superseded = |state, ticket| ticket > 0 and ticket < state.ticket

    ## True when `ticket` matches the currently active in-flight request.
    is_current : State, U64 -> Bool
    is_current = |state, ticket| state.active and state.ticket == ticket

    ## True if `ticket` would currently be accepted by `complete`.
    matches_ticket : State, U64 -> Bool
    matches_ticket = |state, ticket| state.active and state.ticket == ticket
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
            and Request.is_current(started, 1)
            and !Request.is_current(started, 2)
            and Request.matches_ticket(started, 1)
            and !Request.matches_ticket(started, 2)
            and Request.is_idle(Request.cancel(started))
            and !Request.matches(Request.cancel(started), 1)
            and !Request.is_current(Request.cancel(started), 1)
            and !Request.matches_ticket(Request.cancel(started), 1)
    Err(_) => Bool.False
}
expect !Request.can_begin({ ticket: 18446744073709551615, active: Bool.False })

expect !Request.has_started(Request.initial)
expect Request.is_stale(Request.initial, 0)
expect Request.is_stale(Request.initial, 1)
expect Request.next_ticket(Request.initial) == Ok(1)
expect Request.remaining_tickets(Request.initial) == 18446744073709551615
expect !Request.is_exhausted(Request.initial)
expect !Request.is_superseded(Request.initial, 0)
expect match Request.begin(Request.initial) {
    Ok(first) => match Request.begin(first) {
        Ok(second) =>
            Request.has_started(second)
                and !Request.is_stale(second, 2)
                and Request.is_stale(second, 1)
                and Request.next_ticket(second) == Ok(3)
                and Request.remaining_tickets(second) == 18446744073709551613
                and Request.is_superseded(second, 1)
                and !Request.is_superseded(second, 2)
                and !Request.is_superseded(second, 0)
        Err(_) => Bool.False
    }
    Err(_) => Bool.False
}
expect Request.is_exhausted({ ticket: 18446744073709551615, active: Bool.False })
expect Request.remaining_tickets({ ticket: 18446744073709551615, active: Bool.False }) == 0
expect Request.next_ticket({ ticket: 18446744073709551615, active: Bool.False }) == Err(Request.Failure.Exhausted)
