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
}
