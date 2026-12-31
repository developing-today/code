## A four-room original episode. All progress is driven by player commands.
Floodgate := {}.{
    Room := [Quay, Store, Pump, Gate].{
        is_eq : Room, Room -> Bool
        is_eq = |a, b| match (a, b) {
            (Room.Quay, Room.Quay) => Bool.True
            (Room.Store, Room.Store) => Bool.True
            (Room.Pump, Room.Pump) => Bool.True
            (Room.Gate, Room.Gate) => Bool.True
            _ => Bool.False
        }
    }
    State := { room : Room, wheel : Bool, running : Bool, drained : Bool, open : Bool, won : Bool }.{
        is_eq : State, State -> Bool
        is_eq = |a, b| a.room == b.room and a.wheel == b.wheel and a.running == b.running and a.drained == b.drained and a.open == b.open and a.won == b.won
    }
    Reply := { state : State, text : Str }.{}

    start : State
    start = { room: Room.Quay, wheel: Bool.False, running: Bool.False, drained: Bool.False, open: Bool.False, won: Bool.False }

    command : State, Str -> Reply
    command = |state, raw| match Str.trim(raw) {
        "look" | "l" => reply(state, look(state))
        "hint" => reply(state, hint(state))
        "help" => reply(state, "Commands: look, hint, inventory, north, east, south, west, read note, take wheel, fit wheel, drain, raise gate, escort keeper.")
        "inventory" | "i" => reply(state, if state.wheel { "You carry a valve wheel." } else { "You carry nothing." })
        line => if state.won { reply(state, "The keeper is safe. The watch is over.") } else { step(state, line) }
    }
}

step : Floodgate.State, Str -> Floodgate.Reply
step = |state, line| match state.room {
    Floodgate.Room.Quay => match line {
        "east" | "e" => go(state, Floodgate.Room.Store)
        "north" | "n" => go(state, Floodgate.Room.Pump)
        "west" | "w" => go(state, Floodgate.Room.Gate)
        _ => refuse(state)
    }
    Floodgate.Room.Store => match line {
        "west" | "w" => go(state, Floodgate.Room.Quay)
        "read note" => reply(state, "The note says to lower the water before raising the floodgate.")
        "take wheel" => if state.running or state.wheel { reply(state, "The spare hook is empty.") }
            else { reply({ ..state, wheel: Bool.True }, "You take the valve wheel.") }
        _ => refuse(state)
    }
    Floodgate.Room.Pump => match line {
        "south" | "s" => go(state, Floodgate.Room.Quay)
        "fit wheel" => if state.running { reply(state, "The wheel is already fitted.") }
            else if !state.wheel { reply(state, "The pump needs a valve wheel.") }
            else { reply({ ..state, wheel: Bool.False, running: Bool.True }, "The wheel fits. The pump is ready.") }
        "drain" => if !state.running { reply(state, "Fit its wheel before using the pump.") }
            else if state.drained { reply(state, "The water is already low.") }
            else { reply({ ..state, drained: Bool.True }, "The pump lowers the water below the gate.") }
        _ => refuse(state)
    }
    Floodgate.Room.Gate => match line {
        "east" | "e" => go(state, Floodgate.Room.Quay)
        "raise gate" => if !state.drained { reply(state, "Water pressure holds the gate shut.") }
            else if state.open { reply(state, "The gate is already raised.") }
            else { reply({ ..state, open: Bool.True }, "You raise the floodgate. The crossing is clear.") }
        "escort keeper" => if !state.open { reply(state, "The keeper cannot cross until the gate is raised.") }
            else { reply({ ..state, won: Bool.True }, "The keeper crosses safely and thanks you for the watch.") }
        _ => refuse(state)
    }
}

look : Floodgate.State -> Str
look = |state| match state.room {
    Floodgate.Room.Quay => "FLOODGATE WATCH: Store east, pump north, keeper west."
    Floodgate.Room.Store => "A maintenance note and a gear hook. The quay is west."
    Floodgate.Room.Pump => "The pump stands beside the flooded race. The quay is south."
    Floodgate.Room.Gate => if state.won { "The keeper is safely on this side of the gate." }
        else { "A keeper waits on the far side. The quay is east." }
}

hint : Floodgate.State -> Str
hint = |state| {
    if state.won { "HINT: The keeper is safe; the watch is complete." }
    else if state.open { "HINT: Escort the keeper at the gate." }
    else if state.drained { "HINT: Raise the gate now that the water is low." }
    else if state.running { "HINT: Drain the water from the pump room." }
    else if state.wheel { "HINT: Fit the wheel at the pump north of the quay." }
    else { "HINT: Check the store east of the quay for pump parts." }
}

reply : Floodgate.State, Str -> Floodgate.Reply
reply = |state, text| { state, text }

refuse : Floodgate.State -> Floodgate.Reply
refuse = |state| reply(state, "You cannot do that here. Try look or help.")

go : Floodgate.State, Floodgate.Room -> Floodgate.Reply
go = |state, room| {
    moved : Floodgate.State
    moved = { ..state, room }
    reply(moved, look(moved))
}
