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
}

clear : DirectionInput.Held
clear = { north: Bool.False, east: Bool.False, south: Bool.False, west: Bool.False }

toggle : DirectionInput.Held, DirectionInput.Direction, Bool -> DirectionInput.Held
toggle = |held, direction, down| match direction {
    DirectionInput.Direction.North => { ..held, north: down }
    DirectionInput.Direction.East => { ..held, east: down }
    DirectionInput.Direction.South => { ..held, south: down }
    DirectionInput.Direction.West => { ..held, west: down }
}

bit : Bool -> I64
bit = |value| if value { 1 } else { 0 }
