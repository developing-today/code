## Track an anchored row selection across clicks, range extensions and deletions.
Selection := {}.{
    Span := { anchor : U64, cursor : U64 }.{
        is_eq : Span, Span -> Bool
        is_eq = |a, b| a.anchor == b.anchor and a.cursor == b.cursor
    }
    Bounds := { start : U64, end : U64 }.{}

    ## A plain pick resets the anchor. Extending preserves it even after crossing it.
    pick : U64, [Empty, Selected(Span)], U64, Bool -> [Empty, Selected(Span)]
    pick = |total, current, row, extend| {
        if row >= total {
            Selection.resize(total, current)
        } else {
            next_anchor = match Selection.resize(total, current) {
                Empty => row
                Selected(prior) => if extend { prior.anchor } else { row }
            }
            Selected({ anchor: next_anchor, cursor: row })
        }
    }

    resize : U64, [Empty, Selected(Span)] -> [Empty, Selected(Span)]
    resize = |total, current| match current {
        Empty => Empty
        Selected(prior) => {
            if total == 0 {
                Empty
            } else {
                Selected({
                    anchor: if prior.anchor < total { prior.anchor } else { total - 1 },
                    cursor: if prior.cursor < total { prior.cursor } else { total - 1 },
                })
            }
        }
    }

    ## Rebase an anchored selection after the caller removes one row from the
    ## old list. Keep every surviving selected row and the extension direction.
    ## When the only selected row disappears, select its successor or the last
    ## remaining row. An invalid deletion only normalizes stale endpoints.
    after_remove : U64, [Empty, Selected(Span)], U64 -> [Empty, Selected(Span)]
    after_remove = |total, current, removed| {
        normalized = Selection.resize(total, current)
        if removed >= total {
            normalized
        } else if total == 1 {
            Empty
        } else {
            match normalized {
                Empty => Empty
                Selected(span) => {
                    remaining = total - 1
                    Selected({
                        anchor: remove_endpoint(span.anchor, span.cursor, removed, remaining),
                        cursor: remove_endpoint(span.cursor, span.anchor, removed, remaining),
                    })
                }
            }
        }
    }

    ## Rebase after an already applied contiguous deletion in the old list.
    ## Invalid spans only normalize stale endpoints. No per-row replay.
    after_remove_range : U64, [Empty, Selected(Span)], U64, U64 -> [Empty, Selected(Span)]
    after_remove_range = |total, current, start, removed_count| {
        normalized = Selection.resize(total, current)
        if removed_count == 0 or start >= total {
            normalized
        } else if removed_count > total - start {
            normalized
        } else if removed_count == total {
            Empty
        } else match normalized {
            Empty => Empty
            Selected(span) => {
                past = start + removed_count
                remaining = total - removed_count
                Selected({
                    anchor: remove_range_endpoint(span.anchor, span.cursor, start, past, remaining),
                    cursor: remove_range_endpoint(span.cursor, span.anchor, start, past, remaining),
                })
            }
        }
    }

    ## Rebase after inserting rows before the given index in the old list.
    ## Keep the anchor/cursor on the same surviving rows. New rows between
    ## those endpoints are covered by the contiguous selection.
    ## Invalid or overflowing inserts only normalize stale endpoints.
    after_insert_range : U64, [Empty, Selected(Span)], U64, U64 -> [Empty, Selected(Span)]
    after_insert_range = |total, current, before, inserted_count| {
        normalized = resize(total, current)
        if before > total or inserted_count > 18446744073709551615 - total {
            normalized
        } else match normalized {
            Empty => Empty
            Selected(span) => Selected({
                anchor: if span.anchor >= before { span.anchor + inserted_count } else { span.anchor },
                cursor: if span.cursor >= before { span.cursor + inserted_count } else { span.cursor },
            })
        }
    }

    ## Normalize either drag direction into the same half-open interval as Page.
    bounds : U64, [Empty, Selected(Span)] -> Bounds
    bounds = |total, current| match Selection.resize(total, current) {
        Empty => { start: 0, end: 0 }
        Selected(span) => {
            if span.anchor <= span.cursor {
                { start: span.anchor, end: span.cursor + 1 }
            } else {
                { start: span.cursor, end: span.anchor + 1 }
            }
        }
    }

    ## Select every row in a non-empty list, or Empty when total is 0.
    select_all : U64 -> [Empty, Selected(Span)]
    select_all = |total| {
        if total == 0 {
            Empty
        } else {
            Selected({ anchor: 0, cursor: total - 1 })
        }
    }

    ## Number of rows covered by the normalized selection.
    count : U64, [Empty, Selected(Span)] -> U64
    count = |total, current| {
        span = Selection.bounds(total, current)
        span.end - span.start
    }

    ## True when row lies inside the normalized selection interval.
    contains : U64, [Empty, Selected(Span)], U64 -> Bool
    contains = |total, current, row| {
        span = Selection.bounds(total, current)
        row >= span.start and row < span.end
    }

    ## Collapse a selection onto a single surviving row at the requested edge.
    collapse : U64, [Empty, Selected(Span)], [ToStart, ToEnd, ToAnchor, ToCursor] -> [Empty, Selected(Span)]
    collapse = |total, current, edge| match Selection.resize(total, current) {
        Empty => Empty
        Selected(span) => {
            row = match edge {
                ToStart => if span.anchor <= span.cursor { span.anchor } else { span.cursor }
                ToEnd => if span.anchor <= span.cursor { span.cursor } else { span.anchor }
                ToAnchor => span.anchor
                ToCursor => span.cursor
            }
            Selected({ anchor: row, cursor: row })
        }
    }

    ## Return Bool.True when the normalized selection covers zero rows.
    is_empty : U64, [Empty, Selected(Span)] -> Bool
    is_empty = |total, current| match Selection.resize(total, current) {
        Empty => Bool.True
        Selected(_) => Bool.False
    }

    ## Collapse a normalized selection down to its cursor row.
    collapse_to_cursor : U64, [Empty, Selected(Span)] -> [Empty, Selected(Span)]
    collapse_to_cursor = |total, current| Selection.collapse(total, current, ToCursor)

    ## Collapse a normalized selection down to its anchor row.
    collapse_to_anchor : U64, [Empty, Selected(Span)] -> [Empty, Selected(Span)]
    collapse_to_anchor = |total, current| Selection.collapse(total, current, ToAnchor)

    ## Move the selection cursor by one row (`Up` or `Down`), clamping at list edges.
    ## From `Empty`, `Down` enters at row `0` and `Up` enters at `total - 1`.
    step : U64, [Empty, Selected(Span)], [Up, Down], Bool -> [Empty, Selected(Span)]
    step = |total, current, dir, extend| {
        if total == 0 {
            Empty
        } else {
            match Selection.resize(total, current) {
                Empty => {
                    row = match dir {
                        Down => 0
                        Up => total - 1
                    }
                    Selected({ anchor: row, cursor: row })
                }
                Selected(span) => {
                    next_cursor = match dir {
                        Up => if span.cursor == 0 { 0 } else { span.cursor - 1 }
                        Down => if span.cursor + 1 >= total { total - 1 } else { span.cursor + 1 }
                    }
                    next_anchor = if extend { span.anchor } else { next_cursor }
                    Selected({ anchor: next_anchor, cursor: next_cursor })
                }
            }
        }
    }

    ## True when the normalized selection covers exactly one row.
    is_single : U64, [Empty, Selected(Span)] -> Bool
    is_single = |total, current| Selection.count(total, current) == 1

    ## True when `total > 0` and the normalized selection covers every row.
    is_all : U64, [Empty, Selected(Span)] -> Bool
    is_all = |total, current| total > 0 and Selection.count(total, current) == total

    ## True when the normalized selection extends upward (`cursor < anchor`).
    is_reversed : U64, [Empty, Selected(Span)] -> Bool
    is_reversed = |total, current| match Selection.resize(total, current) {
        Empty => Bool.False
        Selected(span) => span.cursor < span.anchor
    }

    ## Jump the cursor to the first (`ToStart`) or last (`ToEnd`) row,
    ## preserving the anchor when `extend` is `Bool.True` (Home / End keys).
    jump : U64, [Empty, Selected(Span)], [ToStart, ToEnd], Bool -> [Empty, Selected(Span)]
    jump = |total, current, edge, extend| {
        if total == 0 {
            Empty
        } else {
            target = match edge {
                ToStart => 0
                ToEnd => total - 1
            }
            Selection.pick(total, current, target, extend)
        }
    }

    ## Toggle a single row: clears to `Empty` if `row` is the sole selected row,
    ## otherwise selects `row` without extending.
    toggle : U64, [Empty, Selected(Span)], U64 -> [Empty, Selected(Span)]
    toggle = |total, current, row| {
        if row >= total {
            Selection.resize(total, current)
        } else if Selection.is_single(total, current) and Selection.contains(total, current, row) {
            Empty
        } else {
            Selected({ anchor: row, cursor: row })
        }
    }

    ## Return the normalized cursor row, or `Err(Empty)` when no row is selected.
    cursor_row : U64, [Empty, Selected(Span)] -> Try(U64, [Empty])
    cursor_row = |total, current| match Selection.resize(total, current) {
        Empty => Err(Empty)
        Selected(span) => Ok(span.cursor)
    }

    ## Return the normalized anchor row, or `Err(Empty)` when no row is selected.
    anchor_row : U64, [Empty, Selected(Span)] -> Try(U64, [Empty])
    anchor_row = |total, current| match Selection.resize(total, current) {
        Empty => Err(Empty)
        Selected(span) => Ok(span.anchor)
    }

    ## Move the selection cursor by `delta` rows (`Up` or `Down`), clamping at list edges.
    ## From `Empty` with `delta > 0`, `Down` enters at row `0` and `Up` enters at `total - 1`.
    step_by : U64, [Empty, Selected(Span)], [Up, Down], U64, Bool -> [Empty, Selected(Span)]
    step_by = |total, current, dir, delta, extend| {
        if total == 0 {
            Empty
        } else {
            match Selection.resize(total, current) {
                Empty => {
                    if delta == 0 {
                        Empty
                    } else {
                        row = match dir {
                            Down => 0
                            Up => total - 1
                        }
                        Selected({ anchor: row, cursor: row })
                    }
                }
                Selected(span) => {
                    next_cursor = match dir {
                        Up => if delta >= span.cursor { 0 } else { span.cursor - delta }
                        Down => if delta >= (total - 1) - span.cursor { total - 1 } else { span.cursor + delta }
                    }
                    next_anchor = if extend { span.anchor } else { next_cursor }
                    Selected({ anchor: next_anchor, cursor: next_cursor })
                }
            }
        }
    }

    ## Swap the normalized `anchor` and `cursor` endpoints of an active selection.
    flip : U64, [Empty, Selected(Span)] -> [Empty, Selected(Span)]
    flip = |total, current| match Selection.resize(total, current) {
        Empty => Empty
        Selected(span) => Selected({ anchor: span.cursor, cursor: span.anchor })
    }

    ## Construct a forward selection covering the half-open interval `[start, end)`
    ## clamped to `total`. Returns `Empty` when `total == 0`, `start >= end`, or `start >= total`.
    from_bounds : U64, U64, U64 -> [Empty, Selected(Span)]
    from_bounds = |total, start, end| {
        if total == 0 or start >= end or start >= total {
            Empty
        } else {
            clamped_end = if end > total { total } else { end }
            Selected({ anchor: start, cursor: clamped_end - 1 })
        }
    }

    ## Return the lowest selected row index, or `Err(Empty)` when no row is selected.
    first_row : U64, [Empty, Selected(Span)] -> Try(U64, [Empty])
    first_row = |total, current| match Selection.resize(total, current) {
        Empty => Err(Empty)
        Selected(span) => Ok(if span.anchor <= span.cursor { span.anchor } else { span.cursor })
    }

    ## Return the highest selected row index, or `Err(Empty)` when no row is selected.
    last_row : U64, [Empty, Selected(Span)] -> Try(U64, [Empty])
    last_row = |total, current| match Selection.resize(total, current) {
        Empty => Err(Empty)
        Selected(span) => Ok(if span.anchor <= span.cursor { span.cursor } else { span.anchor })
    }

    ## True when the normalized selection overlaps the half-open interval `[start, end)`.
    intersects : U64, [Empty, Selected(Span)], U64, U64 -> Bool
    intersects = |total, current, start, end| {
        if start >= end {
            Bool.False
        } else {
            span = Selection.bounds(total, current)
            span.start < span.end and span.start < end and start < span.end
        }
    }

    ## Reorient an active selection so `anchor <= cursor` while preserving the covered span.
    normalize_direction : U64, [Empty, Selected(Span)] -> [Empty, Selected(Span)]
    normalize_direction = |total, current| match Selection.resize(total, current) {
        Empty => Empty
        Selected(span) => {
            if span.anchor <= span.cursor {
                Selected(span)
            } else {
                Selected({ anchor: span.cursor, cursor: span.anchor })
            }
        }
    }

    ## True when the normalized selection covers two or more rows.
    is_multi : U64, [Empty, Selected(Span)] -> Bool
    is_multi = |total, current| Selection.count(total, current) >= 2

    ## True when `start < end` and the normalized selection completely covers `[start, end)`.
    contains_range : U64, [Empty, Selected(Span)], U64, U64 -> Bool
    contains_range = |total, current, start, end| {
        if start >= end {
            Bool.False
        } else {
            span = Selection.bounds(total, current)
            span.start < span.end and span.start <= start and end <= span.end
        }
    }

    ## Extend the active selection to `row` while preserving its anchor (Shift+Click).
    extend_to : U64, [Empty, Selected(Span)], U64 -> [Empty, Selected(Span)]
    extend_to = |total, current, row| Selection.pick(total, current, row, Bool.True)

    ## Translate the normalized selection span up or down by `delta` rows without
    ## shrinking its width, clamping at `[0, total - 1]`.
    shift : U64, [Empty, Selected(Span)], [Up, Down], U64 -> [Empty, Selected(Span)]
    shift = |total, current, dir, delta| match Selection.resize(total, current) {
        Empty => Empty
        Selected(span) => {
            lo = if span.anchor <= span.cursor { span.anchor } else { span.cursor }
            hi = if span.anchor <= span.cursor { span.cursor } else { span.anchor }
            match dir {
                Up => {
                    move = if delta > lo { lo } else { delta }
                    Selected({ anchor: span.anchor - move, cursor: span.cursor - move })
                }
                Down => {
                    room = (total - 1) - hi
                    move = if delta > room { room } else { delta }
                    Selected({ anchor: span.anchor + move, cursor: span.cursor + move })
                }
            }
        }
    }

    ## Construct a single-row selection at `row` when `row < total`, or `Empty` otherwise.
    select_single : U64, U64 -> [Empty, Selected(Span)]
    select_single = |total, row| {
        if row >= total {
            Empty
        } else {
            Selected({ anchor: row, cursor: row })
        }
    }

    ## Expand an active selection outward by `delta` rows on both ends, clamped to
    ## `[0, total - 1]` while preserving its extension direction.
    expand_by : U64, [Empty, Selected(Span)], U64 -> [Empty, Selected(Span)]
    expand_by = |total, current, delta| match Selection.resize(total, current) {
        Empty => Empty
        Selected(span) => {
            lo = if span.anchor <= span.cursor { span.anchor } else { span.cursor }
            hi = if span.anchor <= span.cursor { span.cursor } else { span.anchor }
            new_lo = if delta >= lo { 0 } else { lo - delta }
            room = (total - 1) - hi
            new_hi = if delta >= room { total - 1 } else { hi + delta }
            if span.anchor <= span.cursor {
                Selected({ anchor: new_lo, cursor: new_hi })
            } else {
                Selected({ anchor: new_hi, cursor: new_lo })
            }
        }
    }

    ## Return the half-open intersection of the normalized selection with `[start, end)`,
    ## or `{ start: 0, end: 0 }` when disjoint or empty.
    intersection_bounds : U64, [Empty, Selected(Span)], U64, U64 -> Bounds
    intersection_bounds = |total, current, start, end| {
        if start >= end {
            { start: 0, end: 0 }
        } else {
            span = Selection.bounds(total, current)
            lo = if span.start > start { span.start } else { start }
            hi = if span.end < end { span.end } else { end }
            if lo >= hi {
                { start: 0, end: 0 }
            } else {
                { start: lo, end: hi }
            }
        }
    }

    ## Empty selection constant for callers initializing or clearing selection state.
    clear : [Empty, Selected(Span)]
    clear = Empty

    ## Current clamped cursor row index, if a selection is active.
    cursor : U64, [Empty, Selected(Span)] -> [None, At(U64)]
    cursor = |total, current| match Selection.resize(total, current) {
        Empty => None
        Selected(span) => At(span.cursor)
    }

    ## Current clamped anchor row index, if a selection is active.
    anchor : U64, [Empty, Selected(Span)] -> [None, At(U64)]
    anchor = |total, current| match Selection.resize(total, current) {
        Empty => None
        Selected(span) => At(span.anchor)
    }
}

remove_endpoint : U64, U64, U64, U64 -> U64
remove_endpoint = |endpoint, other, removed, remaining| {
    if endpoint > removed {
        endpoint - 1
    } else if endpoint < removed {
        endpoint
    } else if other < removed or removed == remaining {
        removed - 1
    } else {
        removed
    }
}

remove_range_endpoint : U64, U64, U64, U64, U64 -> U64
remove_range_endpoint = |endpoint, other, start, past, remaining| {
    if endpoint < start {
        endpoint
    } else if endpoint >= past {
        endpoint - (past - start)
    } else if other < start or start == remaining {
        start - 1
    } else {
        start
    }
}

expect Selection.select_all(0) == Empty
expect Selection.is_empty(5, Empty) == Bool.True
expect Selection.is_empty(0, Selected({ anchor: 0, cursor: 2 })) == Bool.True
expect Selection.is_empty(5, Selection.select_all(5)) == Bool.False
expect Selection.count(5, Selection.select_all(5)) == 5
expect Selection.count(5, Selected({ anchor: 4, cursor: 2 })) == 3
expect Selection.contains(5, Selected({ anchor: 4, cursor: 2 }), 3) == Bool.True
expect Selection.contains(5, Selected({ anchor: 4, cursor: 2 }), 1) == Bool.False
expect {
    collapsed = Selection.collapse_to_cursor(5, Selected({ anchor: 1, cursor: 4 }))
    Selection.count(5, collapsed) == 1 and Selection.contains(5, collapsed, 4) == Bool.True
}
expect {
    collapsed = Selection.collapse_to_anchor(5, Selected({ anchor: 1, cursor: 4 }))
    Selection.count(5, collapsed) == 1 and Selection.contains(5, collapsed, 1) == Bool.True
}
expect Selection.step(0, Empty, Down, Bool.False) == Empty
expect spans(Selection.step(5, Empty, Down, Bool.False), 0, 0)
expect spans(Selection.step(5, Empty, Up, Bool.False), 4, 4)
expect spans(Selection.step(5, Selected({ anchor: 1, cursor: 2 }), Down, Bool.True), 1, 3)
expect spans(Selection.step(5, Selected({ anchor: 1, cursor: 0 }), Up, Bool.False), 0, 0)
expect Selection.is_single(5, Selected({ anchor: 2, cursor: 2 })) == Bool.True
expect Selection.is_single(5, Selected({ anchor: 2, cursor: 3 })) == Bool.False
expect Selection.is_all(5, Selection.select_all(5)) == Bool.True
expect Selection.is_all(0, Empty) == Bool.False
expect Selection.is_reversed(5, Selected({ anchor: 3, cursor: 1 })) == Bool.True
expect Selection.is_reversed(5, Selected({ anchor: 1, cursor: 3 })) == Bool.False
expect Selection.is_reversed(5, Empty) == Bool.False
expect Selection.jump(0, Empty, ToEnd, Bool.False) == Empty
expect spans(Selection.jump(5, Selected({ anchor: 2, cursor: 2 }), ToEnd, Bool.True), 2, 4)
expect spans(Selection.jump(5, Selected({ anchor: 2, cursor: 4 }), ToStart, Bool.False), 0, 0)
expect Selection.toggle(5, Selected({ anchor: 2, cursor: 2 }), 2) == Empty
expect spans(Selection.toggle(5, Selected({ anchor: 1, cursor: 3 }), 2), 2, 2)

## Test helper: whether a selection is exactly the span from `anchor` to
## `cursor`, since a nominal `Range` has no `==`.
spans = |state, anchor, cursor| match state {
    Selected(span) => span.anchor == anchor and span.cursor == cursor
    Empty => Bool.False
}
expect Selection.cursor_row(5, Empty) == Err(Empty)
expect Selection.cursor_row(5, Selected({ anchor: 1, cursor: 4 })) == Ok(4)
expect Selection.cursor_row(3, Selected({ anchor: 1, cursor: 9 })) == Ok(2)
expect Selection.anchor_row(5, Empty) == Err(Empty)
expect Selection.anchor_row(5, Selected({ anchor: 1, cursor: 4 })) == Ok(1)
expect Selection.step_by(5, Empty, Down, 0, Bool.False) == Empty
expect spans(Selection.step_by(5, Empty, Down, 3, Bool.False), 0, 0)
expect spans(Selection.step_by(5, Empty, Up, 3, Bool.False), 4, 4)
expect spans(Selection.step_by(10, Selected({ anchor: 2, cursor: 3 }), Down, 4, Bool.True), 2, 7)
expect spans(Selection.step_by(10, Selected({ anchor: 2, cursor: 3 }), Down, 99, Bool.False), 9, 9)
expect spans(Selection.step_by(10, Selected({ anchor: 6, cursor: 3 }), Up, 99, Bool.True), 6, 0)
expect Selection.flip(5, Empty) == Empty
expect spans(Selection.flip(5, Selected({ anchor: 1, cursor: 4 })), 4, 1)
expect Selection.from_bounds(0, 0, 2) == Empty
expect Selection.from_bounds(5, 3, 3) == Empty
expect Selection.from_bounds(5, 5, 7) == Empty
expect spans(Selection.from_bounds(5, 1, 4), 1, 3)
expect spans(Selection.from_bounds(5, 2, 99), 2, 4)
expect Selection.first_row(5, Empty) == Err(Empty)
expect Selection.first_row(5, Selected({ anchor: 4, cursor: 1 })) == Ok(1)
expect Selection.last_row(5, Empty) == Err(Empty)
expect Selection.last_row(5, Selected({ anchor: 4, cursor: 1 })) == Ok(4)
expect Selection.intersects(5, Empty, 0, 5) == Bool.False
expect Selection.intersects(5, Selected({ anchor: 1, cursor: 3 }), 2, 2) == Bool.False
expect Selection.intersects(5, Selected({ anchor: 1, cursor: 3 }), 3, 5) == Bool.True
expect Selection.intersects(5, Selected({ anchor: 1, cursor: 3 }), 4, 5) == Bool.False
expect Selection.normalize_direction(5, Empty) == Empty
expect spans(Selection.normalize_direction(5, Selected({ anchor: 4, cursor: 1 })), 1, 4)
expect spans(Selection.normalize_direction(5, Selected({ anchor: 1, cursor: 4 })), 1, 4)
expect Selection.is_multi(5, Empty) == Bool.False
expect Selection.is_multi(5, Selected({ anchor: 2, cursor: 2 })) == Bool.False
expect Selection.is_multi(5, Selected({ anchor: 2, cursor: 3 })) == Bool.True
expect Selection.contains_range(5, Empty, 0, 1) == Bool.False
expect Selection.contains_range(5, Selected({ anchor: 1, cursor: 3 }), 2, 2) == Bool.False
expect Selection.contains_range(5, Selected({ anchor: 1, cursor: 3 }), 1, 4) == Bool.True
expect Selection.contains_range(5, Selected({ anchor: 1, cursor: 3 }), 1, 5) == Bool.False
expect spans(Selection.extend_to(5, Selected({ anchor: 1, cursor: 2 }), 4), 1, 4)
expect spans(Selection.extend_to(5, Empty, 3), 3, 3)
expect Selection.shift(5, Empty, Down, 2) == Empty
expect spans(Selection.shift(10, Selected({ anchor: 2, cursor: 4 }), Down, 3), 5, 7)
expect spans(Selection.shift(10, Selected({ anchor: 2, cursor: 4 }), Down, 99), 7, 9)
expect spans(Selection.shift(10, Selected({ anchor: 4, cursor: 2 }), Up, 99), 2, 0)
expect Selection.select_single(0, 0) == Empty
expect Selection.select_single(5, 5) == Empty
expect spans(Selection.select_single(5, 3), 3, 3)
expect Selection.expand_by(10, Empty, 2) == Empty
expect spans(Selection.expand_by(10, Selected({ anchor: 3, cursor: 5 }), 2), 1, 7)
expect spans(Selection.expand_by(10, Selected({ anchor: 5, cursor: 3 }), 99), 9, 0)
expect {
    b_empty = Selection.intersection_bounds(10, Empty, 2, 6)
    b_disjoint = Selection.intersection_bounds(10, Selected({ anchor: 1, cursor: 2 }), 5, 8)
    b_partial = Selection.intersection_bounds(10, Selected({ anchor: 2, cursor: 6 }), 4, 9)
    b_inv = Selection.intersection_bounds(10, Selected({ anchor: 2, cursor: 6 }), 5, 5)
    b_empty.start == 0 and b_empty.end == 0
        and b_disjoint.start == 0 and b_disjoint.end == 0
        and b_partial.start == 4 and b_partial.end == 7
        and b_inv.start == 0 and b_inv.end == 0
}
expect Selection.is_empty(5, Selection.clear)
expect !Selection.is_single(5, Selection.clear)
expect Selection.cursor(5, Selection.clear) == None
expect Selection.anchor(5, Selection.clear) == None
expect {
    one = Selection.pick(5, Selection.clear, 2, Bool.False)
    extended = Selection.pick(5, one, 4, Bool.True)
    collapsed = Selection.collapse(5, extended, ToEnd)
    Selection.anchor(5, extended) == At(2)
        and Selection.cursor(5, extended) == At(4)
        and Selection.cursor(5, collapsed) == At(4)
}
