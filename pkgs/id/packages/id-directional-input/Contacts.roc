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

    ## True when no active pointer contacts are currently tracked.
    is_empty : State -> Bool
    is_empty = |state| List.len(state.contacts) == 0

    ## True when the contact table has reached its 16-pointer capacity.
    is_full : State -> Bool
    is_full = |state| List.len(state.contacts) >= 16

    ## True when a given hardware pointer ID is currently held.
    has_contact : State, U64 -> Bool
    has_contact = |state, id| List.fold(state.contacts, Bool.False, |found, contact|
        found or contact.id == id
    )

    ## Look up the held direction for a specific pointer ID.
    direction_of : State, U64 -> Try(DirectionInput.Direction, [NotFound])
    direction_of = |state, id| List.fold(state.contacts, Err(NotFound), |acc, contact|
        if contact.id == id { Ok(contact.direction) } else { acc }
    )

    ## Drop all active pointer contacts.
    clear : State -> State
    clear = |_| { contacts: [] }
}

expect {
    s0 = Contacts.start({})
    Contacts.is_empty(s0) and not Contacts.is_full(s0) and Contacts.count(s0) == 0
}

expect {
    s0 = Contacts.start({})
    match Contacts.hold(s0, 7, DirectionInput.Direction.North) {
        Ok(s1) =>
            Contacts.count(s1) == 1
            and Contacts.has_contact(s1, 7)
            and not Contacts.has_contact(s1, 8)
            and match Contacts.direction_of(s1, 7) {
                Ok(DirectionInput.Direction.North) => Bool.True
                _ => Bool.False
            }
        Err(_) => Bool.False
    }
}

expect {
    s0 = Contacts.start({})
    match Contacts.hold(s0, 1, DirectionInput.Direction.East) {
        Ok(s1) =>
            match Contacts.hold(s1, 1, DirectionInput.Direction.West) {
                Ok(s2) =>
                    Contacts.count(s2) == 1
                    and match Contacts.direction_of(s2, 1) {
                        Ok(DirectionInput.Direction.West) => Bool.True
                        _ => Bool.False
                    }
                Err(_) => Bool.False
            }
        Err(_) => Bool.False
    }
}

expect {
    s0 = Contacts.start({})
    match Contacts.hold(s0, 2, DirectionInput.Direction.South) {
        Ok(s1) => {
            cleared = Contacts.clear(s1)
            Contacts.is_empty(cleared) and match Contacts.direction_of(cleared, 2) {
                Err(NotFound) => Bool.True
                _ => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}
