import Floodgate

## Canonical BL3 state for the Floodgate Watch, independent of other chapters.
FloodgateCheckpoint := {}.{
    Failure := [BadFormat, UnreachableState].{}

    snapshot : Floodgate.State -> Try(Str, Failure)
    snapshot = |state| {
        if !valid(state) { Err(Failure.UnreachableState) }
        else {
            room = match state.room {
                Floodgate.Room.Quay => "Q"
                Floodgate.Room.Store => "S"
                Floodgate.Room.Pump => "P"
                Floodgate.Room.Gate => "G"
            }
            Ok(Str.join_with(["BL3:", room, bit(state.wheel), bit(state.running),
                bit(state.drained), bit(state.open), bit(state.won)], ""))
        }
    }

    restore : Str -> Try(Floodgate.State, Failure)
    restore = |token| match Str.to_utf8(token) {
        [66, 76, 51, 58, room, wheel, running, drained, open, won] => {
            if !List.all([wheel, running, drained, open, won], |value| value == 48 or value == 49) {
                Err(Failure.BadFormat)
            } else {
                decoded = match room {
                    81 => Ok(Floodgate.Room.Quay)
                    83 => Ok(Floodgate.Room.Store)
                    80 => Ok(Floodgate.Room.Pump)
                    71 => Ok(Floodgate.Room.Gate)
                    _ => Err(Failure.BadFormat)
                }
                match decoded {
                    Err(reason) => Err(reason)
                    Ok(place) => {
                        state : Floodgate.State
                        state = { room: place, wheel: wheel == 49, running: running == 49,
                            drained: drained == 49, open: open == 49, won: won == 49 }
                        if valid(state) { Ok(state) } else { Err(Failure.UnreachableState) }
                    }
                }
            }
        }
        _ => Err(Failure.BadFormat)
    }
}

bit : Bool -> Str
bit = |flag| if flag { "1" } else { "0" }

valid : Floodgate.State -> Bool
valid = |state| {
    at_gate = match state.room {
        Floodgate.Room.Gate => Bool.True
        _ => Bool.False
    }
    !(state.wheel and state.running) and (!state.drained or state.running)
        and (!state.open or state.drained) and (!state.won or (state.open and at_gate))
}
