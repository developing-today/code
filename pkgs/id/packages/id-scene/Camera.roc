## Follow a target in a bounded world and cull tiles using half-open intervals.
Camera := {}.{
    Span := { start : U64, end : U64 }.{}

    ## Use independently on each axis. An oversized window shows the entire world.
    follow : U64, U64, U64 -> Span
    follow = |extent, window, target| {
        clamped_width = if window > extent { extent } else { window }
        half = clamped_width / 2
        desired = if target < half { 0 } else { target - half }
        last = extent - clamped_width
        start = if desired > last { last } else { desired }
        { start, end: start + clamped_width }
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

    ## True when a span covers zero coordinates (empty or inverted).
    is_empty : Span -> Bool
    is_empty = |span| span.end <= span.start

    ## Midpoint coordinate of a span, computed without U64 addition overflow.
    ## Returns `span.start` for empty or inverted spans.
    center : Span -> U64
    center = |span| {
        if span.end <= span.start {
            span.start
        } else {
            span.start + (span.end - span.start) / 2
        }
    }

    ## Clamp `point` into the inclusive coordinate range `[span.start, span.end - 1]`.
    clamp_point : Span, U64 -> Try(U64, [EmptySpan])
    clamp_point = |span, point| {
        if span.end <= span.start {
            Err(EmptySpan)
        } else if point < span.start {
            Ok(span.start)
        } else if point >= span.end {
            Ok(span.end - 1)
        } else {
            Ok(point)
        }
    }

    ## Convert a view-relative offset back to a world coordinate if inside `[0, width(view))`.
    from_local : Span, U64 -> Try(U64, [Invisible])
    from_local = |view, offset| {
        if view.end <= view.start or offset >= view.end - view.start {
            Err(Invisible)
        } else {
            Ok(view.start + offset)
        }
    }

    ## Expand a half-open span symmetrically by `margin` within `[0, extent]` without underflow or overflow.
    pad : Span, U64, U64 -> Span
    pad = |span, margin, extent| {
        base_start = if span.start > extent { extent } else { span.start }
        base_end = if span.end > extent { extent } else { span.end }
        start = if base_start > margin { base_start - margin } else { 0 }
        end = if extent - base_end > margin { base_end + margin } else { extent }
        { start, end }
    }

    ## Pan a span by a signed delta clamped within `[0, extent]` while preserving its width.
    shift : Span, I64, U64 -> Span
    shift = |span, delta, extent| {
        w = width(span)
        clamped_w = if w > extent { extent } else { w }
        max_start = extent - clamped_w
        base_start = if span.start > max_start { max_start } else { span.start }
        start = if delta >= 0 {
            step = I64.to_u64_wrap(delta)
            if max_start - base_start > step { base_start + step } else { max_start }
        } else {
            step = I64.to_u64_wrap(-(delta + 1)) + 1
            if base_start > step { base_start - step } else { 0 }
        }
        { start, end: start + clamped_w }
    }

    ## Smallest bounding half-open span covering both inputs; ignores empty or inverted spans.
    union : Span, Span -> Span
    union = |a, b| {
        if is_empty(a) {
            b
        } else if is_empty(b) {
            a
        } else {
            start = if a.start < b.start { a.start } else { b.start }
            end = if a.end > b.end { a.end } else { b.end }
            { start, end }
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

expect Camera.is_empty({ start: 10, end: 10 }) and
    Camera.is_empty({ start: 15, end: 10 }) and
    !Camera.is_empty({ start: 10, end: 11 })

expect Camera.center({ start: 10, end: 20 }) == 15 and
    Camera.center({ start: 10, end: 10 }) == 10 and
    Camera.center({ start: 18446744073709551605, end: 18446744073709551615 }) == 18446744073709551610

expect Camera.clamp_point({ start: 10, end: 20 }, 5) == Ok(10) and
    Camera.clamp_point({ start: 10, end: 20 }, 15) == Ok(15) and
    Camera.clamp_point({ start: 10, end: 20 }, 20) == Ok(19) and
    Camera.clamp_point({ start: 10, end: 10 }, 10) == Err(EmptySpan)

expect Camera.from_local({ start: 71, end: 101 }, 0) == Ok(71) and
    Camera.from_local({ start: 71, end: 101 }, 29) == Ok(100) and
    Camera.from_local({ start: 71, end: 101 }, 30) == Err(Invisible) and
    Camera.from_local({ start: 10, end: 10 }, 0) == Err(Invisible)

expect (match Camera.pad({ start: 10, end: 20 }, 4, 100) { s__ => s__.start == 6 and s__.end == 24 }) and
    (match Camera.pad({ start: 2, end: 98 }, 10, 100) { s__ => s__.start == 0 and s__.end == 100 })

expect (match Camera.shift({ start: 10, end: 20 }, 5, 100) { s__ => s__.start == 15 and s__.end == 25 }) and
    (match Camera.shift({ start: 10, end: 20 }, -15, 100) { s__ => s__.start == 0 and s__.end == 10 }) and
    (match Camera.shift({ start: 85, end: 95 }, 20, 100) { s__ => s__.start == 90 and s__.end == 100 })

expect (match Camera.union({ start: 10, end: 20 }, { start: 15, end: 30 }) { s__ => s__.start == 10 and s__.end == 30 }) and
    (match Camera.union({ start: 5, end: 5 }, { start: 12, end: 18 }) { s__ => s__.start == 12 and s__.end == 18 }) and
    (match Camera.union({ start: 12, end: 18 }, { start: 20, end: 10 }) { s__ => s__.start == 12 and s__.end == 18 })
