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

    ## Width of a half-open span; inverted spans report zero.
    span_len : Span -> U64
    span_len = |span| if span.end >= span.start { span.end - span.start } else { 0 }

    ## True when a half-open span contains no points.
    is_empty : Span -> Bool
    is_empty = |span| span.start >= span.end

    ## Half-open membership test: `span.start <= point < span.end`.
    contains : Span, U64 -> Bool
    contains = |span, point| point >= span.start and point < span.end

    ## True when two non-empty half-open spans share at least one coordinate.
    overlaps : Span, Span -> Bool
    overlaps = |a, b| a.start < a.end and b.start < b.end and a.start < b.end and b.start < a.end

    ## Clamp a coordinate into the valid integer range `[span.start, span.end - 1]`.
    clamp_point : Span, U64 -> Try(U64, [EmptySpan])
    clamp_point = |span, point| {
        if span.start >= span.end {
            Err(EmptySpan)
        } else if point < span.start {
            Ok(span.start)
        } else if point >= span.end {
            Ok(span.end - 1)
        } else {
            Ok(point)
        }
    }

    ## Bounding span covering both valid half-open spans (e.g., dirty-rect merge).
    union : Span, Span -> Try(Span, [InvalidSpan])
    union = |a, b| {
        if a.start > a.end or b.start > b.end {
            Err(InvalidSpan)
        } else {
            Ok({
                start: if a.start < b.start { a.start } else { b.start },
                end: if a.end > b.end { a.end } else { b.end },
            })
        }
    }
}

expect Camera.span_len({ start: 4, end: 12 }) == 8
expect Camera.span_len({ start: 10, end: 4 }) == 0
expect Camera.is_empty({ start: 5, end: 5 }) == Bool.True
expect Camera.contains({ start: 4, end: 12 }, 4) == Bool.True
expect Camera.contains({ start: 4, end: 12 }, 12) == Bool.False
expect Camera.overlaps({ start: 0, end: 5 }, { start: 5, end: 10 }) == Bool.False
expect Camera.overlaps({ start: 0, end: 6 }, { start: 5, end: 10 }) == Bool.True
expect Camera.clamp_point({ start: 4, end: 12 }, 2) == Ok(4)
expect Camera.clamp_point({ start: 4, end: 12 }, 99) == Ok(11)
expect Camera.clamp_point({ start: 4, end: 4 }, 4) == Err(EmptySpan)
expect Camera.union({ start: 4, end: 8 }, { start: 2, end: 10 }) == Ok({ start: 2, end: 10 })
expect Camera.union({ start: 9, end: 4 }, { start: 2, end: 10 }) == Err(InvalidSpan)
