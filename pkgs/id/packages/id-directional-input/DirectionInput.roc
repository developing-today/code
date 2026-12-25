## Combine independently held directions from keyboard, D-pad, and touch.
DirectionInput := {}.{
    Source := [Keyboard, Pad, Touch].{}
    Direction := [North, East, South, West].{}
    Held := { north : Bool, east : Bool, south : Bool, west : Bool }.{}
    State := { keyboard : Held, pad : Held, touch : Held }.{}
    Axes := { x : I64, y : I64 }.{}

    start : {} -> State
    start = |_| { keyboard: clear, pad: clear, touch: clear }

    ## Repeated presses and releases are harmless: this writes a held flag.
    set : State, Source, Direction, Bool -> State
    set = |state, source, direction, down| match source {
        Source.Keyboard => { ..state, keyboard: toggle(state.keyboard, direction, down) }
        Source.Pad => { ..state, pad: toggle(state.pad, direction, down) }
        Source.Touch => { ..state, touch: toggle(state.touch, direction, down) }
    }

    ## Release only the disconnected or cancelled source.
    cancel : State, Source -> State
    cancel = |state, source| match source {
        Source.Keyboard => { ..state, keyboard: clear }
        Source.Pad => { ..state, pad: clear }
        Source.Touch => { ..state, touch: clear }
    }

    ## East and south are positive. Opposite directions cancel per axis.
    axes : State -> Axes
    axes = |state| {
        east = state.keyboard.east or state.pad.east or state.touch.east
        west = state.keyboard.west or state.pad.west or state.touch.west
        south = state.keyboard.south or state.pad.south or state.touch.south
        north = state.keyboard.north or state.pad.north or state.touch.north
        { x: bit(east) - bit(west), y: bit(south) - bit(north) }
    }

    ## True when a direction is currently held by any input source.
    ## Release every input source at once, for example on focus loss or pause.
    cancel_all : State -> State
    cancel_all = |_| { keyboard: clear, pad: clear, touch: clear }

    ## Read the held flags for one specific input source.
    source_held : State, Source -> Held
    source_held = |state, source| match source {
        Source.Keyboard => state.keyboard
        Source.Pad => state.pad
        Source.Touch => state.touch
    }

    ## Return true when any input source currently holds the given direction.
    is_held : State, Direction -> Bool
    is_held = |state, direction| match direction {
        Direction.North => state.keyboard.north or state.pad.north or state.touch.north
        Direction.East => state.keyboard.east or state.pad.east or state.touch.east
        Direction.South => state.keyboard.south or state.pad.south or state.touch.south
        Direction.West => state.keyboard.west or state.pad.west or state.touch.west
    }

    ## True when any direction is held by any source.
    any_held : State -> Bool
    any_held = |state|
        is_held(state, Direction.North)
        or is_held(state, Direction.East)
        or is_held(state, Direction.South)
        or is_held(state, Direction.West)

    ## True when the combined directional axes are both zero.
    is_neutral : State -> Bool
    is_neutral = |state| {
        a = axes(state)
        a.x == 0 and a.y == 0
    }

    ## Release all directions across keyboard, pad, and touch sources.
    clear_all : State -> State
    clear_all = |_| { keyboard: clear, pad: clear, touch: clear }
    ## Return true when at least one direction is held across any input source.
    any_held : State -> Bool
    any_held = |state|
        is_held(state, Direction.North)
            or is_held(state, Direction.East)
            or is_held(state, Direction.South)
            or is_held(state, Direction.West)
}

clear = { north: Bool.False, east: Bool.False, south: Bool.False, west: Bool.False }

toggle = |held, direction, down| match direction {
    DirectionInput.Direction.North => { ..held, north: down }
    DirectionInput.Direction.East => { ..held, east: down }
    DirectionInput.Direction.South => { ..held, south: down }
    DirectionInput.Direction.West => { ..held, west: down }
}

bit = |value| if value { 1 } else { 0 }

expect {
    s0 = DirectionInput.start({})
    DirectionInput.is_neutral(s0) and !DirectionInput.any_held(s0)
}

expect {
    s0 = DirectionInput.start({})
    s1 = DirectionInput.set(s0, DirectionInput.Source.Keyboard, DirectionInput.Direction.East, Bool.True)
    s2 = DirectionInput.set(s1, DirectionInput.Source.Touch, DirectionInput.Direction.South, Bool.True)
    a = DirectionInput.axes(s2)
    a.x == 1
    and a.y == 1
    and DirectionInput.is_held(s2, DirectionInput.Direction.East)
    and DirectionInput.is_held(s2, DirectionInput.Direction.South)
    and !DirectionInput.is_neutral(s2)
}

expect {
    s0 = DirectionInput.start({})
    s1 = DirectionInput.set(s0, DirectionInput.Source.Keyboard, DirectionInput.Direction.East, Bool.True)
    s2 = DirectionInput.set(s1, DirectionInput.Source.Pad, DirectionInput.Direction.West, Bool.True)
    # Opposite directions cancel to neutral while still marked held.
    DirectionInput.is_neutral(s2) and DirectionInput.any_held(s2)
}

expect {
    s0 = DirectionInput.start({})
    s1 = DirectionInput.set(s0, DirectionInput.Source.Keyboard, DirectionInput.Direction.North, Bool.True)
    s2 = DirectionInput.set(s1, DirectionInput.Source.Touch, DirectionInput.Direction.East, Bool.True)
    s3 = DirectionInput.cancel(s2, DirectionInput.Source.Touch)
    s4 = DirectionInput.clear_all(s3)
    DirectionInput.is_held(s3, DirectionInput.Direction.North)
    and !DirectionInput.is_held(s3, DirectionInput.Direction.East)
    and !DirectionInput.any_held(s4)
    and DirectionInput.is_neutral(s4)
}
