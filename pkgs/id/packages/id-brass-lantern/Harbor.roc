## Recover a fogbound pilot boat after the first signal has been heard.
Harbor := {}.{
    Room := [Pier, Shed, Tower].{}
    State := { room : Room, rope : Bool, beam : Bool, won : Bool }.{}
    Reply := { state : State, text : Str }.{}
    Failure := [BadFormat, UnreachableState].{}

    start : State
    start = { room: Room.Pier, rope: Bool.False, beam: Bool.False, won: Bool.False }

    command : State, Str -> Reply
    command = |state, line| {
        if line == "look" or line == "l" { answer(state, look(state)) }
        else if line == "inventory" or line == "i" {
            answer(state, if state.rope { "You carry a floating rescue line." } else { "You carry nothing." })
        } else if line == "help" {
            answer(state, "Commands: look, inventory, east, west, north, south, read log, take line, aim east, aim west, throw line.")
        } else if state.won { answer(state, "The pilot is safe on the pier.") }
        else { match state.room {
            Room.Pier =>
                if line == "east" or line == "e" { go(state, Room.Shed) }
                else if line == "north" or line == "n" { go(state, Room.Tower) }
                else if line == "throw line" {
                    if !state.rope { answer(state, "You need something to throw. Try the shed.") }
                    else if !state.beam { answer(state, "The pilot cannot see the line. Use the tower beacon.") }
                    else { answer({ ..state, won: Bool.True }, "The pilot catches the line. You pull them to safety.") }
                } else { refuse(state) }
            Room.Shed =>
                if line == "west" or line == "w" { go(state, Room.Pier) }
                else if line == "read log" { answer(state, "The log says the rescue channel lies east of the tower.") }
                else if line == "take line" and !state.rope {
                    answer({ ..state, rope: Bool.True }, "You coil the floating rescue line.")
                } else { refuse(state) }
            Room.Tower =>
                if line == "south" or line == "s" { go(state, Room.Pier) }
                else if line == "aim east" { answer({ ..state, beam: Bool.True }, "The beacon lights the eastern rescue channel.") }
                else if line == "aim west" { answer({ ..state, beam: Bool.False }, "The beam sweeps an empty breakwater.") }
                else { refuse(state) }
        } }
    }

    snapshot : State -> Try(Str, Failure)
    snapshot = |state| {
        if !valid(state) { Err(Failure.UnreachableState) }
        else {
            room = match state.room {
                Room.Pier => "P"
                Room.Shed => "S"
                Room.Tower => "T"
            }
            Ok(Str.join_with(["BL2:", room, bit(state.rope), bit(state.beam), bit(state.won)], ""))
        }
    }

    restore : Str -> Try(State, Failure)
    restore = |saved| match Str.to_utf8(saved) {
        [66, 76, 50, 58, room, rope, beam, won] =>
            if !(bit_byte(rope) and bit_byte(beam) and bit_byte(won)) { Err(Failure.BadFormat) }
            else { match room {
                80 => decoded(Room.Pier, rope, beam, won)
                83 => decoded(Room.Shed, rope, beam, won)
                84 => decoded(Room.Tower, rope, beam, won)
                _ => Err(Failure.BadFormat)
            } }
        _ => Err(Failure.BadFormat)
    }
}

look : Harbor.State -> Str
look = |state| match state.room {
    Harbor.Room.Pier => if state.won { "The rescued pilot rests on the pier." }
        else { "HARBOR RESCUE: A pilot boat drifts in the fog. The line shed lies east; the beacon tower is north." }
    Harbor.Room.Shed => if state.rope { "A harbor log remains in the shed. The pier is west." }
        else { "A floating rescue line and a harbor log are here. The pier is west." }
    Harbor.Room.Tower => if state.beam { "The beacon lights the eastern channel. The pier is south." }
        else { "A steerable beacon overlooks the channel. The pier is south." }
}

answer : Harbor.State, Str -> Harbor.Reply
answer = |state, text| { state, text }

refuse : Harbor.State -> Harbor.Reply
refuse = |state| answer(state, "You cannot do that here. Try look or help.")

go : Harbor.State, Harbor.Room -> Harbor.Reply
go = |state, room| {
    next : Harbor.State
    next = { ..state, room }
    answer(next, look(next))
}

bit : Bool -> Str
bit = |flag| if flag { "1" } else { "0" }

bit_byte : U8 -> Bool
bit_byte = |b| b == 48 or b == 49

decoded : Harbor.Room, U8, U8, U8 -> Try(Harbor.State, Harbor.Failure)
decoded = |room, rope, beam, won| {
    state : Harbor.State
    state = { room, rope: rope == 49, beam: beam == 49, won: won == 49 }
    if valid(state) { Ok(state) } else { Err(Harbor.Failure.UnreachableState) }
}

valid : Harbor.State -> Bool
valid = |state| match state.room {
    Harbor.Room.Pier => !state.won or (state.rope and state.beam)
    _ => !state.won
}
