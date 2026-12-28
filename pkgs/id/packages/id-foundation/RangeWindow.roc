## Pure deterministic closed-open integer range `[start, end)` primitive portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Supports bounds clamping, overlap/intersection checks, shifting, and splitting without floating-point arithmetic.
RangeWindow := {}.{
    Span : {
        start : U64,
        end : U64,
    }

    ## Construct a valid closed-open range where `start <= end`.
    init : U64, U64 -> Try(Span, [InvertedRange])
    init = |start, end| {
        if start > end {
            Err(InvertedRange)
        } else {
            Ok({ start: start, end: end })
        }
    }

    ## Number of elements covered by `[start, end)`.
    len : Span -> U64
    len = |span| if span.end >= span.start { span.end - span.start } else { 0 }

    ## True when the range contains zero elements (`start == end`).
    is_empty : Span -> Bool
    is_empty = |span| len(span) == 0

    ## True when `value` lies within `[start, end)`.
    contains : Span, U64 -> Bool
    contains = |span, value| value >= span.start and value < span.end

    ## Clamp `value` into `[start, end]` (returns `start` when empty).
    clamp : Span, U64 -> U64
    clamp = |span, value| {
        if value < span.start {
            span.start
        } else if value > span.end {
            span.end
        } else {
            value
        }
    }

    ## True when two non-empty ranges share at least one index.
    overlaps : Span, Span -> Bool
    overlaps = |a, b| {
        if is_empty(a) or is_empty(b) {
            Bool.False
        } else {
            a.start < b.end and b.start < a.end
        }
    }

    ## Intersection of two ranges, or `Err(Disjoint)` if they do not overlap.
    intersect : Span, Span -> Try(Span, [Disjoint])
    intersect = |a, b| {
        lo = if a.start > b.start { a.start } else { b.start }
        hi = if a.end < b.end { a.end } else { b.end }
        if lo < hi {
            Ok({ start: lo, end: hi })
        } else {
            Err(Disjoint)
        }
    }

    ## Minimal bounding span covering both `a` and `b`.
    union_bounds : Span, Span -> Span
    union_bounds = |a, b| {
        lo = if a.start < b.start { a.start } else { b.start }
        hi = if a.end > b.end { a.end } else { b.end }
        { start: lo, end: hi }
    }

    ## Shift both bounds forward by `delta`.
    shift_right : Span, U64 -> Span
    shift_right = |span, delta| {
        { start: span.start + delta, end: span.end + delta }
    }

    ## Split `[start, end)` at `pivot`, clamped to `[start, end]`.
    split_at : Span, U64 -> { left : Span, right : Span }
    split_at = |span, pivot| {
        mid = clamp(span, pivot)
        {
            left: { start: span.start, end: mid },
            right: { start: mid, end: span.end },
        }
    }

    ## Compact diagnostic string (e.g. `"[10, 25)"`).
    format_span : Span -> Str
    format_span = |span| {
        Str.join_with(["[", span.start.to_str(), ", ", span.end.to_str(), ")"], "")
    }
}

expect RangeWindow.init(10, 5) == Err(InvertedRange)
expect RangeWindow.init(10, 10) == Ok({ start: 10, end: 10 })
expect RangeWindow.len({ start: 10, end: 25 }) == 15
expect RangeWindow.is_empty({ start: 10, end: 10 }) == Bool.True
expect RangeWindow.is_empty({ start: 10, end: 11 }) == Bool.False
expect RangeWindow.contains({ start: 10, end: 25 }, 10) == Bool.True
expect RangeWindow.contains({ start: 10, end: 25 }, 25) == Bool.False
expect RangeWindow.clamp({ start: 10, end: 25 }, 3) == 10
expect RangeWindow.clamp({ start: 10, end: 25 }, 30) == 25
expect RangeWindow.overlaps({ start: 0, end: 10 }, { start: 10, end: 20 }) == Bool.False
expect RangeWindow.overlaps({ start: 0, end: 11 }, { start: 10, end: 20 }) == Bool.True
expect RangeWindow.intersect({ start: 0, end: 15 }, { start: 10, end: 20 }) == Ok({ start: 10, end: 15 })
expect RangeWindow.intersect({ start: 0, end: 10 }, { start: 10, end: 20 }) == Err(Disjoint)
expect RangeWindow.union_bounds({ start: 5, end: 10 }, { start: 2, end: 18 }) == { start: 2, end: 18 }
expect RangeWindow.shift_right({ start: 5, end: 10 }, 4) == { start: 9, end: 14 }
expect RangeWindow.split_at({ start: 10, end: 20 }, 14) == { left: { start: 10, end: 14 }, right: { start: 14, end: 20 } }
expect RangeWindow.format_span({ start: 10, end: 25 }) == "[10, 25)"
