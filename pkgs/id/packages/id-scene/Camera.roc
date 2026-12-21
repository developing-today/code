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

    ## Length of a half-open span; returns 0 for empty or inverted spans.
    width : Span -> U64
    width = |span| if span.end > span.start { span.end - span.start } else { 0 }

    ## True when `point` falls inside the half-open interval `[span.start, span.end)`.
    contains : Span, U64 -> Bool
    contains = |span, point| point >= span.start and point < span.end

    ## True when two half-open spans share at least one coordinate.
    overlaps : Span, Span -> Bool
    overlaps = |a, b| {
        start = if a.start > b.start { a.start } else { b.start }
        end = if a.end < b.end { a.end } else { b.end }
        start < end
    }

    ## Convert a world coordinate to a view-relative offset if inside `[view.start, view.end)`.
    to_local : Span, U64 -> Try(U64, [Invisible])
    to_local = |view, point| {
        if contains(view, point) {
            Ok(point - view.start)
        } else {
            Err(Invisible)
        }
    }
}

expect Camera.width({ start: 10, end: 25 }) == 15 and
    Camera.width({ start: 10, end: 10 }) == 0 and
    Camera.width({ start: 25, end: 10 }) == 0

expect Camera.contains({ start: 10, end: 20 }, 10) and
    Camera.contains({ start: 10, end: 20 }, 19) and
    !Camera.contains({ start: 10, end: 20 }, 9) and
    !Camera.contains({ start: 10, end: 20 }, 20)

expect Camera.overlaps({ start: 0, end: 10 }, { start: 9, end: 20 }) and
    !Camera.overlaps({ start: 0, end: 10 }, { start: 10, end: 20 }) and
    !Camera.overlaps({ start: 5, end: 5 }, { start: 0, end: 10 })

expect Camera.to_local({ start: 71, end: 101 }, 71) == Ok(0) and
    Camera.to_local({ start: 71, end: 101 }, 100) == Ok(29) and
    Camera.to_local({ start: 71, end: 101 }, 70) == Err(Invisible) and
    Camera.to_local({ start: 71, end: 101 }, 101) == Err(Invisible)
