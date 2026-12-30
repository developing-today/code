## Pure deterministic text caret and selection range math portable across Android, desktop, web, and CLI Roc hosts.
## Tracks anchor and focus offsets without underflow and clamps cleanly when backing text length changes.
CaretClamp := {}.{
    Caret : {
        anchor : U64,
        focus : U64,
    }

    ## Create a collapsed caret at `pos`.
    collapsed : U64 -> Caret
    collapsed = |pos| {
        anchor: pos,
        focus: pos,
    }

    ## Create a directional selection from `anchor` to `focus`.
    range : U64, U64 -> Caret
    range = |anchor, focus| {
        anchor: anchor,
        focus: focus,
    }

    ## Clamp both `anchor` and `focus` into `[0, text_len]`.
    clamp_to_length : Caret, U64 -> Caret
    clamp_to_length = |caret, text_len| {
        a = if caret.anchor > text_len { text_len } else { caret.anchor }
        f = if caret.focus > text_len { text_len } else { caret.focus }
        { anchor: a, focus: f }
    }

    ## Lower bound of the selection.
    selection_start : Caret -> U64
    selection_start = |caret| if caret.anchor <= caret.focus { caret.anchor } else { caret.focus }

    ## Upper bound of the selection.
    selection_end : Caret -> U64
    selection_end = |caret| if caret.anchor >= caret.focus { caret.anchor } else { caret.focus }

    ## Length of the selected span in code units / characters.
    selection_len : Caret -> U64
    selection_len = |caret| selection_end(caret) - selection_start(caret)

    ## True when anchor and focus point to the same offset.
    is_collapsed : Caret -> Bool
    is_collapsed = |caret| caret.anchor == caret.focus

    ## Collapse any active selection to its start offset.
    collapse_to_start : Caret -> Caret
    collapse_to_start = |caret| collapsed(selection_start(caret))

    ## Collapse any active selection to its end offset.
    collapse_to_end : Caret -> Caret
    collapse_to_end = |caret| collapsed(selection_end(caret))

    ## Move collapsed caret left by one (clamped at 0), or collapse an active selection to its start.
    move_left : Caret -> Caret
    move_left = |caret| {
        if is_collapsed(caret) {
            if caret.focus == 0 {
                collapsed(0)
            } else {
                collapsed(caret.focus - 1)
            }
        } else {
            collapse_to_start(caret)
        }
    }

    ## Move collapsed caret right by one (clamped at `text_len`), or collapse an active selection to its end.
    move_right : Caret, U64 -> Caret
    move_right = |caret, text_len| {
        if is_collapsed(caret) {
            next = if caret.focus >= text_len { text_len } else { caret.focus + 1 }
            collapsed(next)
        } else {
            clamp_to_length(collapse_to_end(caret), text_len)
        }
    }

    ## Extend selection focus right by `delta` (clamped at `text_len`), preserving `anchor`.
    extend_right : Caret, U64, U64 -> Caret
    extend_right = |caret, delta, text_len| {
        a = if caret.anchor > text_len { text_len } else { caret.anchor }
        sum = caret.focus + delta
        f = if sum > text_len { text_len } else { sum }
        { anchor: a, focus: f }
    }
}

expect {
    c0 = CaretClamp.collapsed(0)
    sel = CaretClamp.range(8, 3)
    clamped = CaretClamp.clamp_to_length(sel, 5)
    ext = CaretClamp.extend_right(CaretClamp.collapsed(2), 4, 5)
    CaretClamp.is_collapsed(c0) == Bool.True
        and CaretClamp.move_left(c0) == { anchor: 0, focus: 0 }
        and CaretClamp.move_right(c0, 5) == { anchor: 1, focus: 1 }
        and CaretClamp.selection_start(sel) == 3
        and CaretClamp.selection_end(sel) == 8
        and CaretClamp.selection_len(sel) == 5
        and CaretClamp.is_collapsed(sel) == Bool.False
        and CaretClamp.move_left(sel) == { anchor: 3, focus: 3 }
        and CaretClamp.move_right(sel, 10) == { anchor: 8, focus: 8 }
        and clamped == { anchor: 5, focus: 3 }
        and ext == { anchor: 2, focus: 5 }
}
