import input.Contacts
import input.DirectionInput

ContactsConsumer := {}.{}

east : Contacts.State, U64 -> Contacts.State
east = |state, id| Contacts.hold(state, id, DirectionInput.Direction.East) ?? state

west : Contacts.State, U64 -> Contacts.State
west = |state, id| Contacts.hold(state, id, DirectionInput.Direction.West) ?? state

north : Contacts.State, U64 -> Contacts.State
north = |state, id| Contacts.hold(state, id, DirectionInput.Direction.North) ?? state

axes : Contacts.State -> DirectionInput.Axes
axes = |state| DirectionInput.axes(Contacts.project(state, DirectionInput.start({})))

expect Contacts.count(Contacts.start({})) == 0

expect {
    both = east(east(Contacts.start({}), 1), 2)
    after = Contacts.release(both, 1)
    a = axes(after)
    Contacts.count(after) == 1 and a.x == 1
}

expect {
    slide = west(east(Contacts.start({}), 1), 1)
    a = axes(slide)
    Contacts.count(slide) == 1 and a.x == -1
}

expect {
    opposite = west(east(Contacts.start({}), 1), 2)
    a = axes(opposite)
    b = axes(Contacts.release(opposite, 2))
    a.x == 0 and b.x == 1
}

expect {
    touches = north(east(Contacts.start({}), 2), 0)
    a = axes(Contacts.release(touches, 99))
    a.x == 1 and a.y == -1
}

expect {
    keyboard = DirectionInput.set(DirectionInput.start({}), DirectionInput.Source.Keyboard, DirectionInput.Direction.West, Bool.True)
    stale = DirectionInput.set(keyboard, DirectionInput.Source.Touch, DirectionInput.Direction.North, Bool.True)
    a = DirectionInput.axes(Contacts.project(Contacts.start({}), stale))
    a.x == -1 and a.y == 0
}

full : Contacts.State
full = List.fold(List.repeat(0.U8, 16), Contacts.start({}), |state, _| east(state, Contacts.count(state)))

expect match Contacts.hold(full, 16, DirectionInput.Direction.North) {
    Err(Contacts.Failure.AtCapacity) => Contacts.count(full) == 16
    _ => Bool.False
}

expect match Contacts.hold(full, 0, DirectionInput.Direction.North) {
    Ok(updated) => {
        a = axes(updated)
        Contacts.count(updated) == 16 and a.x == 1 and a.y == -1
    }
    _ => Bool.False
}
