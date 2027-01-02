## Overflow-safe unsigned interval clamping, intersection, and basis-point scaling.
Clamp := {}.{
    Bounds : { low : U64, high : U64 }

    u64_max : U64
    u64_max = 18446744073709551615

    ## Construct a closed interval `[low, high]`, rejecting inverted bounds.
    range : U64, U64 -> Try(Bounds, [InvertedBounds])
    range = |low, high| {
        if low > high { Err(InvertedBounds) }
        else { Ok({ low, high }) }
    }

    ## Clamp `value` into `[low, high]`, rejecting inverted bounds.
    value : U64, U64, U64 -> Try(U64, [InvertedBounds])
    value = |x, low, high| {
        if low > high { Err(InvertedBounds) }
        else if x < low { Ok(low) }
        else if x > high { Ok(high) }
        else { Ok(x) }
    }

    ## Clamp `x` into an already-validated `Bounds`.
    into : U64, Bounds -> U64
    into = |x, r| {
        if x < r.low { r.low }
        else if x > r.high { r.high }
        else { x }
    }

    ## True when `r.low <= x <= r.high`.
    contains : Bounds, U64 -> Bool
    contains = |r, x| x >= r.low and x <= r.high

    ## Width `r.high - r.low` (0 when `r.low == r.high` or inverted).
    span : Bounds -> U64
    span = |r| if r.high >= r.low { r.high - r.low } else { 0 }

    ## True when two closed intervals share at least one point.
    overlaps : Bounds, Bounds -> Bool
    overlaps = |a, b| a.low <= b.high and b.low <= a.high

    ## Intersection of two closed intervals, or `Err(Disjoint)` when empty.
    intersect : Bounds, Bounds -> Try(Bounds, [Disjoint])
    intersect = |a, b| {
        low = if a.low > b.low { a.low } else { b.low }
        high = if a.high < b.high { a.high } else { b.high }
        if low > high { Err(Disjoint) } else { Ok({ low, high }) }
    }

    ## Smallest closed interval covering both `a` and `b`.
    hull : Bounds, Bounds -> Bounds
    hull = |a, b| {
        low = if a.low < b.low { a.low } else { b.low }
        high = if a.high > b.high { a.high } else { b.high }
        { low, high }
    }

    ## Saturating addition on `U64`.
    add_sat : U64, U64 -> U64
    add_sat = |a, b| {
        if a > u64_max - b { u64_max } else { a + b }
    }

    ## Saturating subtraction on `U64`.
    sub_sat : U64, U64 -> U64
    sub_sat = |a, b| {
        if a <= b { 0 } else { a - b }
    }

    ## Shift a range upward by `delta` with saturation at `u64_max`.
    shift_up : Bounds, U64 -> Bounds
    shift_up = |r, delta| { low: add_sat(r.low, delta), high: add_sat(r.high, delta) }

    ## Shift a range downward by `delta` with saturation at `0`.
    shift_down : Bounds, U64 -> Bounds
    shift_down = |r, delta| { low: sub_sat(r.low, delta), high: sub_sat(r.high, delta) }

    ## Map `x` within `r` to basis points in `[0, 10000]` without overflowing `offset * 10000`.
    ## Returns `0` for zero-width ranges (`r.low == r.high`).
    to_bps : U64, Bounds -> U64
    to_bps = |x, r| {
        width = span(r)
        if width == 0 {
            0
        } else {
            clamped = into(x, r)
            offset = clamped - r.low
            if offset <= u64_max / 10000 {
                (offset * 10000) / width
            } else {
                q = width / 10000
                if q == 0 { 10000 } else { offset / q }
            }
        }
    }

    ## Map basis points `bps` (clamped to `[0, 10000]`) back into `r`.
    from_bps : U64, Bounds -> U64
    from_bps = |bps, r| {
        capped = if bps > 10000 { 10000 } else { bps }
        width = span(r)
        if width == 0 or capped == 0 {
            r.low
        } else if capped == 10000 {
            r.high
        } else if width <= u64_max / 10000 {
            r.low + (width * capped) / 10000
        } else {
            r.low + (width / 10000) * capped
        }
    }
}

expect Clamp.range(10, 5) == Err(InvertedBounds)
expect Clamp.range(5, 10) == Ok({ low: 5, high: 10 })
expect Clamp.value(3, 5, 10) == Ok(5)
expect Clamp.value(7, 5, 10) == Ok(7)
expect Clamp.value(15, 5, 10) == Ok(10)
expect Clamp.value(7, 10, 5) == Err(InvertedBounds)
expect Clamp.contains({ low: 5, high: 10 }, 5) == Bool.True
expect Clamp.contains({ low: 5, high: 10 }, 11) == Bool.False
expect Clamp.span({ low: 5, high: 10 }) == 5
expect Clamp.span({ low: 8, high: 8 }) == 0
expect Clamp.overlaps({ low: 1, high: 5 }, { low: 5, high: 9 }) == Bool.True
expect Clamp.overlaps({ low: 1, high: 4 }, { low: 5, high: 9 }) == Bool.False
expect Clamp.intersect({ low: 1, high: 7 }, { low: 4, high: 10 }) == Ok({ low: 4, high: 7 })
expect Clamp.intersect({ low: 1, high: 3 }, { low: 4, high: 10 }) == Err(Disjoint)
expect Clamp.hull({ low: 3, high: 5 }, { low: 1, high: 8 }) == { low: 1, high: 8 }
expect Clamp.add_sat(18446744073709551610, 20) == 18446744073709551615
expect Clamp.sub_sat(5, 12) == 0
expect Clamp.to_bps(50, { low: 0, high: 200 }) == 2500
expect Clamp.to_bps(0, { low: 10, high: 10 }) == 0
expect Clamp.from_bps(2500, { low: 0, high: 200 }) == 50
expect Clamp.from_bps(15000, { low: 10, high: 30 }) == 30
