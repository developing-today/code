## Pure deterministic half-open `[start, end)` unsigned span arithmetic portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Enforces `start <= end` so slice ranges, log segments, and viewport windows share identical overlap, intersection, and clamping semantics.
SpanWindow := {}.{
    Span : {
        start : U64,
        end : U64,
    }

    ## Construct a half-open span `[start, end)`, rejecting `start > end`.
    init : U64, U64 -> Try(Span, [InvertedSpan])
    init = |start, end| {
        if start > end {
            Err(InvertedSpan)
        } else {
            Ok({ start: start, end: end })
        }
    }

    ## Construct a half-open span from `start` and `length`.
    from_len : U64, U64 -> Span
    from_len = |start, length| { start: start, end: start + length }

    ## Number of elements in `[start, end)`.
    len : Span -> U64
    len = |span| {
        if span.end <= span.start { 0 } else { span.end - span.start }
    }

    ## True when the span contains zero elements.
    is_empty : Span -> Bool
    is_empty = |span| span.end <= span.start

    ## True when `point` falls inside `[start, end)`.
    contains : Span, U64 -> Bool
    contains = |span, point| point >= span.start and point < span.end

    ## True when two non-empty half-open spans share at least one element.
    overlaps : Span, Span -> Bool
    overlaps = |a, b| {
        if is_empty(a) or is_empty(b) {
            Bool.False
        } else {
            a.start < b.end and b.start < a.end
        }
    }

    ## Compute the non-empty intersection of two spans, or `Err(Disjoint)`.
    intersect : Span, Span -> Try(Span, [Disjoint])
    intersect = |a, b| {
        s = if a.start > b.start { a.start } else { b.start }
        e = if a.end < b.end { a.end } else { b.end }
        if s < e {
            Ok({ start: s, end: e })
        } else {
            Err(Disjoint)
        }
    }

    ## Translate a span forward by `delta`.
    shift_forward : Span, U64 -> Span
    shift_forward = |span, delta| { start: span.start + delta, end: span.end + delta }

    ## Clamp `span` to stay within `bounds`, returning an empty span at the nearer edge if disjoint.
    clamp_to : Span, Span -> Span
    clamp_to = |span, bounds| {
        s = if span.start < bounds.start {
            bounds.start
        } else if span.start > bounds.end {
            bounds.end
        } else {
            span.start
        }
        e = if span.end < s {
            s
        } else if span.end > bounds.end {
            bounds.end
        } else {
            span.end
        }
        { start: s, end: e }
    }
}

expect SpanWindow.init(10, 5) == Err(InvertedSpan)
expect {
    match SpanWindow.init(4, 12) {
        Ok(a) => {
            b = SpanWindow.from_len(8, 10)
            c = SpanWindow.from_len(12, 4)
            shifted = SpanWindow.shift_forward(a, 5)
            clamped = SpanWindow.clamp_to(b, a)
            SpanWindow.len(a) == 8
                and SpanWindow.is_empty(a) == Bool.False
                and SpanWindow.contains(a, 4) == Bool.True
                and SpanWindow.contains(a, 11) == Bool.True
                and SpanWindow.contains(a, 12) == Bool.False
                and SpanWindow.overlaps(a, b) == Bool.True
                and SpanWindow.overlaps(a, c) == Bool.False
                and SpanWindow.intersect(a, b) == Ok({ start: 8, end: 12 })
                and SpanWindow.intersect(a, c) == Err(Disjoint)
                and shifted == { start: 9, end: 17 }
                and clamped == { start: 8, end: 12 }
        }
        Err(_) => Bool.False
    }
}
