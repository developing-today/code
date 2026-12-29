import input.DirectionInput

## Public package regression tests for `input.DirectionInput`.
DirectionInput0014z := {}.{}

axes_are = |state, x, y| {
    axes = DirectionInput.axes(state)
    axes.x == x and axes.y == y
}

## Per-source isolation: releasing one source leaves another source's same direction held.
expect {
    s0 = DirectionInput.start({})
    s1 = DirectionInput.set(s0, DirectionInput.Source.Keyboard, DirectionInput.Direction.East, Bool.True)
    s2 = DirectionInput.set(s1, DirectionInput.Source.Pad, DirectionInput.Direction.East, Bool.True)
    s3 = DirectionInput.set(s2, DirectionInput.Source.Keyboard, DirectionInput.Direction.East, Bool.False)
    kb = DirectionInput.source_held(s3, DirectionInput.Source.Keyboard)
    pad = DirectionInput.source_held(s3, DirectionInput.Source.Pad)
    !kb.east
        and pad.east
        and DirectionInput.is_held(s3, DirectionInput.Direction.East)
        and axes_are(s3, 1, 0)
}

## Diagonal movement across all three sources and opposite-axis cancellation.
expect {
    s0 = DirectionInput.start({})
    s1 = DirectionInput.set(s0, DirectionInput.Source.Keyboard, DirectionInput.Direction.North, Bool.True)
    s2 = DirectionInput.set(s1, DirectionInput.Source.Touch, DirectionInput.Direction.West, Bool.True)
    s3 = DirectionInput.set(s2, DirectionInput.Source.Pad, DirectionInput.Direction.South, Bool.True)
    axes_are(s2, -1, -1)
        and axes_are(s3, -1, 0)
        and DirectionInput.is_held(s3, DirectionInput.Direction.North)
        and DirectionInput.is_held(s3, DirectionInput.Direction.South)
        and !DirectionInput.is_neutral(s3)
}

## `cancel` clears only the targeted source; `cancel_all` and `clear_all` reset every source.
expect {
    s0 = DirectionInput.start({})
    s1 = DirectionInput.set(s0, DirectionInput.Source.Keyboard, DirectionInput.Direction.West, Bool.True)
    s2 = DirectionInput.set(s1, DirectionInput.Source.Pad, DirectionInput.Direction.South, Bool.True)
    s3 = DirectionInput.set(s2, DirectionInput.Source.Touch, DirectionInput.Direction.East, Bool.True)
    after_pad = DirectionInput.cancel(s3, DirectionInput.Source.Pad)
    after_all = DirectionInput.cancel_all(after_pad)
    after_clear = DirectionInput.clear_all(s3)
    axes_are(after_pad, 0, 0)
        and DirectionInput.is_neutral(after_pad)
        and DirectionInput.any_held(after_pad)
        and !DirectionInput.is_held(after_pad, DirectionInput.Direction.South)
        and !DirectionInput.any_held(after_all)
        and !DirectionInput.any_held(after_clear)
}
