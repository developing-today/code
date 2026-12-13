## Follow a target in a bounded world and cull tiles using half-open intervals.
Camera := {}.{
    Span := { start : U64, end : U64 }.{}

    ## Use independently on each axis. An oversized window shows the entire world.
    follow : U64, U64, U64 -> Span
    follow = |extent, window, target| {
        width = if window > extent { extent } else { window }
        half = width / 2
        desired = if target < half { 0 } else { target - half }
        last = extent - width
        start = if desired > last { last } else { desired }
        { start, end: start + width }
    }

    ## Return every tile touched by the view, including partially visible tiles.
    tiles : Span, U64 -> Try(Span, [InvalidSpan, ZeroTile])
    tiles = |view, size| {
        if size == 0 {
            Err(ZeroTile)
        } else if view.start > view.end {
            Err(InvalidSpan)
        } else {
            start = view.start / size
            end = if view.start == view.end { start } else { (view.end - 1) / size + 1 }
            Ok({ start, end })
        }
    }

    ## Clip one axis of a sprite or dirty rectangle to the visible interval.
    clip : Span, Span -> Try(Span, [Invisible])
    clip = |view, object| {
        start = if object.start > view.start { object.start } else { view.start }
        end = if object.end < view.end { object.end } else { view.end }
        if start >= end { Err(Invisible) } else { Ok({ start, end }) }
    }
}
