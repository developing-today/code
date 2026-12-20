## Track an anchored row selection across clicks, range extensions and deletions.
Selection := {}.{
    Range := { anchor : U64, cursor : U64 }.{}
    Bounds := { start : U64, end : U64 }.{}

    ## A plain pick resets the anchor. Extending preserves it even after crossing it.
    pick : U64, [Empty, Selected(Range)], U64, Bool -> [Empty, Selected(Range)]
    pick = |total, current, row, extend| {
        if row >= total {
            Selection.resize(total, current)
        } else {
            anchor = match Selection.resize(total, current) {
                Empty => row
                Selected(prior) => if extend { prior.anchor } else { row }
            }
            Selected({ anchor, cursor: row })
        }
    }

    resize : U64, [Empty, Selected(Range)] -> [Empty, Selected(Range)]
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
    after_remove : U64, [Empty, Selected(Range)], U64 -> [Empty, Selected(Range)]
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
    after_remove_range : U64, [Empty, Selected(Range)], U64, U64 -> [Empty, Selected(Range)]
    after_remove_range = |total, current, start, count| {
        normalized = Selection.resize(total, current)
        if count == 0 or start >= total {
            normalized
        } else if count > total - start {
            normalized
        } else if count == total {
            Empty
        } else match normalized {
            Empty => Empty
            Selected(span) => {
                past = start + count
                remaining = total - count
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
    after_insert_range : U64, [Empty, Selected(Range)], U64, U64 -> [Empty, Selected(Range)]
    after_insert_range = |total, current, before, count| {
        normalized = resize(total, current)
        if before > total or count > 18446744073709551615 - total {
            normalized
        } else match normalized {
            Empty => Empty
            Selected(span) => Selected({
                anchor: if span.anchor >= before { span.anchor + count } else { span.anchor },
                cursor: if span.cursor >= before { span.cursor + count } else { span.cursor },
            })
        }
    }

    ## Normalize either drag direction into the same half-open interval as Page.
    bounds : U64, [Empty, Selected(Range)] -> Bounds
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

    ## Number of selected rows after normalizing against the current list length.
    count : U64, [Empty, Selected(Range)] -> U64
    count = |total, current| {
        span = Selection.bounds(total, current)
        span.end - span.start
    }

    ## True when row falls inside the normalized selection bounds.
    contains : U64, [Empty, Selected(Range)], U64 -> Bool
    contains = |total, current, row| {
        span = Selection.bounds(total, current)
        row >= span.start and row < span.end
    }

    ## Select every row from 0 through total - 1, or Empty for an empty list.
    select_all : U64 -> [Empty, Selected(Range)]
    select_all = |total| {
        if total == 0 {
            Empty
        } else {
            Selected({ anchor: 0, cursor: total - 1 })
        }
    }

    ## Clear any active selection.
    clear : [Empty, Selected(Range)] -> [Empty, Selected(Range)]
    clear = |_| Empty

    ## True when no rows are selected after normalizing against total.
    is_empty : U64, [Empty, Selected(Range)] -> Bool
    is_empty = |total, current| Selection.count(total, current) == 0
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
