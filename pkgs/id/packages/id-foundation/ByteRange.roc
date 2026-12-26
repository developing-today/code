## Pure deterministic half-open byte range `[start, end)` arithmetic portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Provides bounds-checked range construction, overlap/intersection, clamping to a total byte length, and underflow-free splitting.
ByteRange := {}.{
    ByteRange : {
        start : U64,
        end : U64,
    }

    ## Create a half-open byte range `[start, end)` where `start <= end`.
    init : U64, U64 -> Try(ByteRange, [InvalidRange])
    init = |start, end| {
        if start > end {
            Err(InvalidRange)
        } else {
            Ok({
                start: start,
                end: end,
            })
        }
    }

    ## Create a half-open byte range starting at `start` with `len` bytes.
    from_length : U64, U64 -> ByteRange
    from_length = |start, len| {
        start: start,
        end: start + len,
    }

    ## Number of bytes spanned by `range`.
    length : ByteRange -> U64
    length = |range| {
        if range.end >= range.start {
            range.end - range.start
        } else {
            0
        }
    }

    ## True when `range` spans zero bytes.
    is_empty : ByteRange -> Bool
    is_empty = |range| range.start >= range.end

    ## True when `offset` lies within `[range.start, range.end)`.
    contains_offset : ByteRange, U64 -> Bool
    contains_offset = |range, offset| offset >= range.start and offset < range.end

    ## True when two non-empty byte ranges share at least one byte offset.
    overlaps : ByteRange, ByteRange -> Bool
    overlaps = |a, b| {
        if is_empty(a) or is_empty(b) {
            Bool.False
        } else {
            a.start < b.end and b.start < a.end
        }
    }

    ## Return the overlapping half-open range of `a` and `b`, or `Err(Disjoint)` when they do not overlap.
    intersect : ByteRange, ByteRange -> Try(ByteRange, [Disjoint])
    intersect = |a, b| {
        s = if a.start > b.start { a.start } else { b.start }
        e = if a.end < b.end { a.end } else { b.end }
        if s < e {
            Ok({ start: s, end: e })
        } else {
            Err(Disjoint)
        }
    }

    ## Clamp `range` into `[0, total_bytes)`, collapsing to an empty range at `total_bytes` when past the end.
    clamp_to_total : ByteRange, U64 -> ByteRange
    clamp_to_total = |range, total_bytes| {
        s = if range.start > total_bytes { total_bytes } else { range.start }
        e = if range.end > total_bytes { total_bytes } else { range.end }
        if s > e {
            { start: total_bytes, end: total_bytes }
        } else {
            { start: s, end: e }
        }
    }

    ## Split `range` at `offset` (`range.start <= offset <= range.end`) into `{ left, right }`.
    split_at : ByteRange, U64 -> Try({ left : ByteRange, right : ByteRange }, [OutOfBounds])
    split_at = |range, offset| {
        if offset < range.start or offset > range.end {
            Err(OutOfBounds)
        } else {
            Ok({
                left: { start: range.start, end: offset },
                right: { start: offset, end: range.end },
            })
        }
    }
}

expect ByteRange.init(10, 5) == Err(InvalidRange)
expect {
    match ByteRange.init(10, 25) {
        Ok(r) => {
            other = ByteRange.from_length(20, 15)
            clamped = ByteRange.clamp_to_total(other, 30)
            ByteRange.length(r) == 15
                and ByteRange.is_empty(r) == Bool.False
                and ByteRange.contains_offset(r, 10) == Bool.True
                and ByteRange.contains_offset(r, 24) == Bool.True
                and ByteRange.contains_offset(r, 25) == Bool.False
                and ByteRange.overlaps(r, other) == Bool.True
                and ByteRange.intersect(r, other) == Ok({ start: 20, end: 25 })
                and ByteRange.intersect(r, ByteRange.from_length(25, 5)) == Err(Disjoint)
                and clamped == { start: 20, end: 30 }
                and ByteRange.split_at(r, 15) == Ok({ left: { start: 10, end: 15 }, right: { start: 15, end: 25 } })
                and ByteRange.split_at(r, 9) == Err(OutOfBounds)
        }
        Err(_) => Bool.False
    }
}
