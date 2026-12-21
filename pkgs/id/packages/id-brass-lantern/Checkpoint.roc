import Episode

## Stable, canonical save format for the first Brass Lantern episode.
Checkpoint := {}.{
    Failure := [BadFormat, UnreachableState].{}

    snapshot : Episode.State -> Try(Str, Failure)
    snapshot = |state| {
        if !valid(state) { Err(Failure.UnreachableState) }
        else {
            room = match state.room {
                Episode.Room.Entry => "E"
                Episode.Room.Workshop => "W"
                Episode.Room.BellVault => "V"
            }
            Ok(Str.join_with(["BL1:", room, bit(state.lantern), bit(state.oil), bit(state.lit), bit(state.won)], ""))
        }
    }

    restore : Str -> Try(Episode.State, Failure)
    restore = |saved| match Str.to_utf8(saved) {
        [66, 76, 49, 58, room, a, b, c, d] =>
            if !(is_bit(a) and is_bit(b) and is_bit(c) and is_bit(d)) { Err(Failure.BadFormat) }
            else { match room {
                69 => decode(Episode.Room.Entry, a == 49, b == 49, c == 49, d == 49)
                87 => decode(Episode.Room.Workshop, a == 49, b == 49, c == 49, d == 49)
                86 => decode(Episode.Room.BellVault, a == 49, b == 49, c == 49, d == 49)
                _ => Err(Failure.BadFormat)
            } }
        _ => Err(Failure.BadFormat)
    }
}

bit : Bool -> Str
bit = |b| if b { "1" } else { "0" }

is_bit : U8 -> Bool
is_bit = |b| b == 48 or b == 49

decode : Episode.Room, Bool, Bool, Bool, Bool -> Try(Episode.State, Checkpoint.Failure)
decode = |room, lantern, oil, lit, won| {
    state : Episode.State
    state = { room, lantern, oil, lit, won }
    if valid(state) { Ok(state) } else { Err(Checkpoint.Failure.UnreachableState) }
}

valid : Episode.State -> Bool
valid = |state| {
    lamp_valid = !state.lit or (state.lantern and !state.oil)
    room_valid = match state.room {
        Episode.Room.BellVault => state.lit
        _ => !state.won
    }
    lamp_valid and room_valid
}
