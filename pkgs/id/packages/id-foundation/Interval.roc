## Platform-neutral, overflow-safe half-open `[start, end)` unsigned interval primitives.
Interval := {}.{
    u64_max : U64
    u64_max = 18446744073709551615

    ## Construct a validated half-open interval `[start, end)`.
    new : U64, U64 -> Try({ start : U64, end : U64 }, [InvertedBounds])
    new = |start, end| {
        if start > end {
            Err(InvertedBounds)
        } else {
            Ok({ start: start, end: end })
        }
    }

    ## Construct an empty interval anchored at `point`.
    empty_at : U64 -> { start : U64, end : U64 }
    empty_at = |point| { start: point, end: point }

    ## True when the interval contains zero points (`start >= end`).
    is_empty : { start : U64, end : U64 } -> Bool
    is_empty = |r| r.start >= r.end

    ## Number of elements in `[start, end)`.
    len : { start : U64, end : U64 } -> U64
    len = |r| {
        if r.start >= r.end {
            0
        } else {
            r.end - r.start
        }
    }

    ## True when `start <= value < end`.
    contains : { start : U64, end : U64 }, U64 -> Bool
    contains = |r, value| value >= r.start and value < r.end

    ## True when two non-empty intervals share at least one point.
    overlaps : { start : U64, end : U64 }, { start : U64, end : U64 } -> Bool
    overlaps = |a, b| {
        if is_empty(a) or is_empty(b) {
            Bool.False
        } else {
            a.start < b.end and b.start < a.end
        }
    }

    ## Compute the non-empty intersection of two intervals, or `Err(Disjoint)`.
    intersect : { start : U64, end : U64 }, { start : U64, end : U64 } -> Try({ start : U64, end : U64 }, [Disjoint])
    intersect = |a, b| {
        lo = if a.start > b.start { a.start } else { b.start }
        hi = if a.end < b.end { a.end } else { b.end }
        if lo < hi {
            Ok({ start: lo, end: hi })
        } else {
            Err(Disjoint)
        }
    }

    ## Compute the smallest bounding interval covering both `a` and `b`.
    hull : { start : U64, end : U64 }, { start : U64, end : U64 } -> { start : U64, end : U64 }
    hull = |a, b| {
        if is_empty(a) {
            b
        } else if is_empty(b) {
            a
        } else {
            lo = if a.start < b.start { a.start } else { b.start }
            hi = if a.end > b.end { a.end } else { b.end }
            { start: lo, end: hi }
        }
    }

    ## Clamp `value` into `[start, end - 1]` for a non-empty interval.
    clamp_value : { start : U64, end : U64 }, U64 -> Try(U64, [EmptyRange])
    clamp_value = |r, value| {
        if is_empty(r) {
            Err(EmptyRange)
        } else {
            last = r.end - 1
            if value < r.start {
                Ok(r.start)
            } else if value > last {
                Ok(last)
            } else {
                Ok(value)
            }
        }
    }

    ## Shift both bounds forward by `delta` with overflow checking.
    shift : { start : U64, end : U64 }, U64 -> Try({ start : U64, end : U64 }, [Overflow])
    shift = |r, delta| {
        if r.start > u64_max - delta or r.end > u64_max - delta {
            Err(Overflow)
        } else {
            Ok({ start: r.start + delta, end: r.end + delta })
        }
    }

    ## Split an interval at `pivot` into `{ left, right }` (clamped to `[start, end]`).
    split_at : { start : U64, end : U64 }, U64 -> { left : { start : U64, end : U64 }, right : { start : U64, end : U64 } }
    split_at = |r, pivot| {
        cut = if pivot < r.start {
            r.start
        } else if pivot > r.end {
            r.end
        } else {
            pivot
        }
        {
            left: { start: r.start, end: cut },
            right: { start: cut, end: r.end },
        }
    }
}

expect Interval.new(10, 5) == Err(InvertedBounds)
expect Interval.new(10, 10) == Ok({ start: 10, end: 10 })
expect Interval.is_empty(Interval.empty_at(4)) == Bool.True
expect Interval.len({ start: 3, end: 10 }) == 7
expect Interval.contains({ start: 3, end: 10 }, 3) == Bool.True
expect Interval.contains({ start: 3, end: 10 }, 10) == Bool.False
expect Interval.overlaps({ start: 0, end: 5 }, { start: 5, end: 10 }) == Bool.False
expect Interval.overlaps({ start: 0, end: 6 }, { start: 5, end: 10 }) == Bool.True
expect Interval.intersect({ start: 0, end: 6 }, { start: 4, end: 10 }) == Ok({ start: 4, end: 6 })
expect Interval.intersect({ start: 0, end: 5 }, { start: 5, end: 10 }) == Err(Disjoint)
expect Interval.hull({ start: 2, end: 4 }, { start: 8, end: 12 }) == { start: 2, end: 12 }
expect Interval.clamp_value({ start: 10, end: 15 }, 2) == Ok(10)
expect Interval.clamp_value({ start: 10, end: 15 }, 99) == Ok(14)
expect Interval.clamp_value({ start: 10, end: 10 }, 10) == Err(EmptyRange)
expect Interval.shift({ start: 1, end: 5 }, 10) == Ok({ start: 11, end: 15 })
expect Interval.shift({ start: 1, end: Interval.u64_max }, 1) == Err(Overflow)
expect Interval.split_at({ start: 10, end: 20 }, 14) == { left: { start: 10, end: 14 }, right: { start: 14, end: 20 } }
