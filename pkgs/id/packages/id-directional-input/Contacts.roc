import DirectionInput

## Track up to 16 normalized hardware pointer IDs on a virtual D-pad.
Contacts := {}.{
    Contact := { id : U64, direction : DirectionInput.Direction }.{}
    State := { contacts : List(Contact) }.{}
    Failure := [AtCapacity].{}

    start : {} -> State
    start = |_| { contacts: [] }

    count : State -> U64
    count = |state| List.len(state.contacts)

    ## Updating an existing pointer works even when the contact list is full.
    hold : State, U64, DirectionInput.Direction -> Try(State, Failure)
    hold = |state, id, direction| {
        others = List.keep_if(state.contacts, |contact| contact.id != id)
        if List.len(others) >= 16 { Err(Failure.AtCapacity) }
        else {
            contact : Contact
            contact = { id, direction }
            Ok({ contacts: List.append(others, contact) })
        }
    }

    release : State, U64 -> State
    release = |state, id| { contacts: List.keep_if(state.contacts, |contact| contact.id != id) }

    ## Replace the touch source only. Other source ownership is retained.
    project : State, DirectionInput.State -> DirectionInput.State
    project = |state, input| List.fold(state.contacts, DirectionInput.cancel(input, DirectionInput.Source.Touch),
        |combined, contact| DirectionInput.set(combined, DirectionInput.Source.Touch, contact.direction, Bool.True))
}
