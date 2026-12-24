import input.DirectionInput

Consumer := {}.{}

keyboard_east : DirectionInput.State -> DirectionInput.State
keyboard_east = |s| DirectionInput.set(s, DirectionInput.Source.Keyboard, DirectionInput.Direction.East, Bool.True)

touch_east : DirectionInput.State -> DirectionInput.State
touch_east = |s| DirectionInput.set(s, DirectionInput.Source.Touch, DirectionInput.Direction.East, Bool.True)

pad_west : DirectionInput.State -> DirectionInput.State
pad_west = |s| DirectionInput.set(s, DirectionInput.Source.Pad, DirectionInput.Direction.West, Bool.True)

touch_south : DirectionInput.State -> DirectionInput.State
touch_south = |s| DirectionInput.set(s, DirectionInput.Source.Touch, DirectionInput.Direction.South, Bool.True)

keyboard_release : DirectionInput.State -> DirectionInput.State
keyboard_release = |s| DirectionInput.set(s, DirectionInput.Source.Keyboard, DirectionInput.Direction.East, Bool.False)

is_axes : DirectionInput.State, I64, I64 -> Bool
is_axes = |s, x, y| {
    a = DirectionInput.axes(s)
    a.x == x and a.y == y
}

expect is_axes(DirectionInput.start({}), 0, 0)
expect is_axes(touch_south(DirectionInput.start({})), 0, 1)
expect is_axes(keyboard_release(touch_east(keyboard_east(DirectionInput.start({})))), 1, 0)
expect is_axes(pad_west(touch_east(keyboard_east(DirectionInput.start({})))), 0, 0)
expect is_axes(touch_south(pad_west(DirectionInput.start({}))), -1, 1)
expect is_axes(DirectionInput.cancel(touch_south(pad_west(DirectionInput.start({}))), DirectionInput.Source.Touch), -1, 0)
expect is_axes(keyboard_release(keyboard_east(keyboard_east(DirectionInput.start({})))), 0, 0)
expect {
    north = DirectionInput.set(DirectionInput.start({}), DirectionInput.Source.Keyboard, DirectionInput.Direction.North, Bool.True)
    both = touch_south(north)
    is_axes(both, 0, 0) and is_axes(DirectionInput.cancel(both, DirectionInput.Source.Touch), 0, -1)
}
