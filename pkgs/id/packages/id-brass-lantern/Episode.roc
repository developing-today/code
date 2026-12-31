## Restore the abandoned signal bell before the fog rolls in.
Episode := {}.{
    Room := [Entry, Workshop, BellVault].{
        is_eq : Room, Room -> Bool
        is_eq = |a, b| match (a, b) {
            (Room.Entry, Room.Entry) => Bool.True
            (Room.Workshop, Room.Workshop) => Bool.True
            (Room.BellVault, Room.BellVault) => Bool.True
            _ => Bool.False
        }
    }
    State := { room : Room, lantern : Bool, oil : Bool, lit : Bool, won : Bool }.{
        is_eq : State, State -> Bool
        is_eq = |a, b| a.room == b.room and a.lantern == b.lantern and a.oil == b.oil and a.lit == b.lit and a.won == b.won
    }
    Reply := { state : State, text : Str }.{}

    start : State
    start = { room: Room.Entry, lantern: Bool.False, oil: Bool.False, lit: Bool.False, won: Bool.False }

    ## Accepts normalized, lowercase lines from a host. A refused command
    ## never changes state. Look and inventory remain available after a win.
    command : State, Str -> Reply
    command = |state, line| {
        if line == "look" or line == "l" { reply(state, describe(state)) }
        else if line == "inventory" or line == "i" { reply(state, pack(state)) }
        else if line == "hint" { reply(state, hint(state)) }
        else if line == "help" {
            reply(state, "Commands: look, inventory, hint, north, south, east, west, take lantern, take oil, light lantern, ring bell.")
        } else if state.won { reply(state, "The signal is already ringing.") }
        else {
            match state.room {
                Room.Entry => entry(state, line)
                Room.Workshop => workshop(state, line)
                Room.BellVault => vault(state, line)
            }
        }
    }
}

reply : Episode.State, Str -> Episode.Reply
reply = |state, text| { state, text }

describe : Episode.State -> Str
describe = |state| match state.room {
    Episode.Room.Entry =>
        if state.lantern { "The entry passage leads east to a workshop and north to an unlit stair." }
        else { "A brass lantern hangs in the entry. A workshop lies east; an unlit stair leads north." }
    Episode.Room.Workshop =>
        if state.oil or state.lit { "The workshop is empty. The entry lies west." }
        else { "An oil flask sits on the workshop bench. The entry lies west." }
    Episode.Room.BellVault =>
        if state.won { "The bell rings above the fog. The harbor answers." }
        else { "Lantern light reveals a signal bell. The stair leads south." }
}

pack : Episode.State -> Str
pack = |state| {
    if state.lit { "You carry a lit lantern." }
    else if state.lantern and state.oil { "You carry a lantern and an oil flask." }
    else if state.lantern { "You carry an unlit lantern." }
    else if state.oil { "You carry an oil flask." }
    else { "You carry nothing." }
}

move : Episode.State, Episode.Room -> Episode.Reply
move = |state, room| {
    next : Episode.State
    next = { ..state, room }
    reply(next, describe(next))
}

entry : Episode.State, Str -> Episode.Reply
entry = |state, line| {
    if line == "east" or line == "e" { move(state, Episode.Room.Workshop) }
    else if line == "north" or line == "n" {
        if state.lit { move(state, Episode.Room.BellVault) }
        else { reply(state, "The stair is too dark. Bring a light.") }
    } else if line == "take lantern" and !state.lantern {
        reply({ ..state, lantern: Bool.True }, "You take the brass lantern.")
    } else { common(state, line) }
}

workshop : Episode.State, Str -> Episode.Reply
workshop = |state, line| {
    if line == "west" or line == "w" { move(state, Episode.Room.Entry) }
    else if line == "take oil" and !state.oil and !state.lit {
        reply({ ..state, oil: Bool.True }, "You take the oil flask.")
    } else { common(state, line) }
}

vault : Episode.State, Str -> Episode.Reply
vault = |state, line| {
    if line == "south" or line == "s" { move(state, Episode.Room.Entry) }
    else if line == "ring bell" {
        reply({ ..state, won: Bool.True }, "The bell rings above the fog. The harbor answers.")
    } else { common(state, line) }
}

common : Episode.State, Str -> Episode.Reply
common = |state, line| {
    if line == "light lantern" {
        if state.lit { reply(state, "The lantern is already lit.") }
        else if state.lantern and state.oil {
            reply({ ..state, oil: Bool.False, lit: Bool.True }, "The lantern casts a warm circle of light.")
        } else { reply(state, "You need both the lantern and oil.") }
    } else { reply(state, "You cannot do that here. Try look or help.") }
}

hint : Episode.State -> Str
hint = |state| {
    if state.won { "HINT: The bell is ringing. Use next for the harbor rescue." }
    else if !state.lantern { match state.room {
        Episode.Room.Workshop => "HINT: Go west to look for the lantern in the entry."
        _ => "HINT: Look for a lantern in the entry passage."
    } } else if !state.lit {
        if state.oil { "HINT: Use light lantern to combine the lantern and oil." }
        else { match state.room {
            Episode.Room.Workshop => "HINT: Search the workshop bench for oil."
            _ => "HINT: Go east to the workshop for fuel."
        } }
    } else { match state.room {
        Episode.Room.Entry => "HINT: The lantern is lit. Try the north stair."
        Episode.Room.Workshop => "HINT: Go west to the entry, then look for the north stair."
        Episode.Room.BellVault => "HINT: The signal bell is here. Try ringing it."
    } }
}
