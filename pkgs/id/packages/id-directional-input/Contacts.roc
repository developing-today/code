import DirectionInput

## Track up to 16 normalized hardware pointer IDs on a virtual D-pad.
Contacts := {}.{
    Contact := { id : U64, direction : DirectionInput.Direction }.{
        is_eq : Contact, Contact -> Bool
        is_eq = |a, b| a.id == b.id and a.direction == b.direction
    }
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

    ## Return true when no touch contacts are currently held.
    is_empty : State -> Bool
    is_empty = |state| List.is_empty(state.contacts)

    ## Check whether a specific hardware pointer ID is currently tracked.
    is_holding : State, U64 -> Bool
    is_holding = |state, id| List.any(state.contacts, |contact| contact.id == id)

    ## Look up the held direction for a specific hardware pointer ID.
    direction_of : State, U64 -> Try(DirectionInput.Direction, [Missing])
    direction_of = |state, id| match List.first(List.keep_if(state.contacts, |contact| contact.id == id)) {
        Ok(contact) => Ok(contact.direction)
        Err(_) => Err(Missing)
    }

    ## Return the most recently held or updated touch contact, if any.
    latest : State -> Try(Contact, [Empty])
    latest = |state| {
        n = List.len(state.contacts)
        if n == 0 { Err(Empty) }
        else {
            match List.get(state.contacts, n - 1) {
                Ok(contact) => Ok(contact)
                Err(_) => Err(Empty)
            }
        }
    }

    ## Drop all active touch contacts (for example on focus loss or gesture cancel).
    clear : State -> State
    clear = |_| { contacts: [] }
}

expect {
    empty = Contacts.start({})
    Contacts.is_empty(empty) and
        Contacts.count(empty) == 0 and
        !Contacts.is_holding(empty, 1) and
        (match Contacts.direction_of(empty, 1) {
            Err(Missing) => Bool.True
            _ => Bool.False
        }) and
        (match Contacts.latest(empty) {
            Err(Empty) => Bool.True
            _ => Bool.False
        })
}

expect {
    empty = Contacts.start({})
    match Contacts.hold(empty, 10, DirectionInput.Direction.North) {
        Err(_) => Bool.False
        Ok(one) => match Contacts.hold(one, 20, DirectionInput.Direction.East) {
            Err(_) => Bool.False
            Ok(two) => match Contacts.hold(two, 10, DirectionInput.Direction.South) {
                Err(_) => Bool.False
                Ok(updated) => {
                    released = Contacts.release(updated, 20)
                    cleared = Contacts.clear(updated)
                    !Contacts.is_empty(updated) and
                        Contacts.count(updated) == 2 and
                        Contacts.is_holding(updated, 10) and
                        Contacts.direction_of(updated, 10) == Ok(DirectionInput.Direction.South) and
                        Contacts.latest(updated) == Ok({ id: 10, direction: DirectionInput.Direction.South }) and
                        Contacts.count(released) == 1 and
                        !Contacts.is_holding(released, 20) and
                        Contacts.is_empty(cleared)
                }
            }
        }
    }
}

expect {
    base = DirectionInput.set(DirectionInput.start({}), DirectionInput.Source.Keyboard, DirectionInput.Direction.West, Bool.True)
    match Contacts.hold(Contacts.start({}), 7, DirectionInput.Direction.North) {
        Err(_) => Bool.False
        Ok(held) => {
            projected = Contacts.project(held, base)
            after_clear = Contacts.project(Contacts.clear(held), projected)
            DirectionInput.axes(projected).x == -1 and
                DirectionInput.axes(projected).y == -1 and
                DirectionInput.axes(after_clear).x == -1 and
                DirectionInput.axes(after_clear).y == 0
        }
    }
}
