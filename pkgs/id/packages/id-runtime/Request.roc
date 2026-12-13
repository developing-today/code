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
}
