## Move keyboard or controller focus through an ordered mask of enabled controls.
Focus := {}.{
    ## Repair an existing focus cursor after controls change enabled state.
    ## Keep an enabled cursor. Prefer the next enabled control to the
    ## previous one, but do not grant focus when no cursor existed.
    reconcile : List(Bool), [None, At(U64)] -> [None, At(U64)]
    reconcile = |enabled, current| match current {
        None => None
        At(index) => {
            count = List.len(enabled)
            if index >= count {
                backward(enabled, count)
            } else if List.get(enabled, index) ?? Bool.False {
                At(index)
            } else {
                match forward(enabled, index + 1) {
                    At(found) => At(found)
                    None => backward(enabled, index)
                }
            }
        }
    }

    ## An absent or out-of-range cursor enters at the corresponding edge.
    move : List(Bool), [None, At(U64)], [Next, Previous, First, Last], Bool -> [None, At(U64)]
    move = |enabled, current, action, wrap| {
        count = List.len(enabled)
        match action {
            First => forward(enabled, 0)
            Last => backward(enabled, count)
            Next => match current {
                None => forward(enabled, 0)
                At(index) => {
                    if index >= count {
                        forward(enabled, 0)
                    } else {
                        match forward(enabled, index + 1) {
                            None => if wrap { forward(enabled, 0) } else { retain(enabled, index) }
                            At(found) => At(found)
                        }
                    }
                }
            }
            Previous => match current {
                None => backward(enabled, count)
                At(index) => {
                    if index >= count {
                        backward(enabled, count)
                    } else {
                        match backward(enabled, index) {
                            None => if wrap { backward(enabled, count) } else { retain(enabled, index) }
                            At(found) => At(found)
                        }
                    }
                }
            }
        }
    }

    ## Return Bool.True when a focus cursor is active on any control.
    is_focused : [None, At(U64)] -> Bool
    is_focused = |current| match current {
        None => Bool.False
        At(_) => Bool.True
    }

    ## Return Bool.True when focus sits on the exact given control index.
    is_at : [None, At(U64)], U64 -> Bool
    is_at = |current, target| match current {
        None => Bool.False
        At(index) => index == target
    }

    ## Count how many controls in the mask are currently enabled.
    enabled_count : List(Bool) -> U64
    enabled_count = |enabled| List.fold(enabled, 0, |acc, active| if active { acc + 1 } else { acc })

    ## Return Bool.True when at least one control in the mask is enabled.
    has_enabled : List(Bool) -> Bool
    has_enabled = |enabled| match forward(enabled, 0) {
        None => Bool.False
        At(_) => Bool.True
    }

    ## Grant focus to a specific control only when it is in bounds and enabled.
    focus_at : List(Bool), U64 -> [None, At(U64)]
    focus_at = |enabled, index| retain(enabled, index)

    ## Return the first enabled control in the mask, or None when all are disabled.
    first_enabled : List(Bool) -> [None, At(U64)]
    first_enabled = |enabled| forward(enabled, 0)

    ## Return the last enabled control in the mask, or None when all are disabled.
    last_enabled : List(Bool) -> [None, At(U64)]
    last_enabled = |enabled| backward(enabled, List.len(enabled))

    ## Shorthand for advancing focus to the next enabled control.
    next : List(Bool), [None, At(U64)], Bool -> [None, At(U64)]
    next = |enabled, current, wrap| Focus.move(enabled, current, Next, wrap)

    ## Shorthand for moving focus to the previous enabled control.
    previous : List(Bool), [None, At(U64)], Bool -> [None, At(U64)]
    previous = |enabled, current, wrap| Focus.move(enabled, current, Previous, wrap)

    ## Count how many controls in the mask are currently disabled.
    disabled_count : List(Bool) -> U64
    disabled_count = |enabled| List.len(enabled) - Focus.enabled_count(enabled)

    ## Return Bool.True when advancing focus changes the cursor position.
    can_move_next : List(Bool), [None, At(U64)], Bool -> Bool
    can_move_next = |enabled, current, wrap| Focus.move(enabled, current, Next, wrap) != current

    ## Return Bool.True when moving backward changes the cursor position.
    can_move_previous : List(Bool), [None, At(U64)], Bool -> Bool
    can_move_previous = |enabled, current, wrap| Focus.move(enabled, current, Previous, wrap) != current

    ## Return Bool.True when `current` points to an in-bounds enabled control.
    is_valid_cursor : List(Bool), [None, At(U64)] -> Bool
    is_valid_cursor = |enabled, current| match current {
        None => Bool.False
        At(index) => List.get(enabled, index) ?? Bool.False
    }
}

retain : List(Bool), U64 -> [None, At(U64)]
retain = |enabled, index| if (List.get(enabled, index) ?? Bool.False) { At(index) } else { None }

forward : List(Bool), U64 -> [None, At(U64)]
forward = |enabled, index| match List.get(enabled, index) {
    Err(_) => None
    Ok(active) => if active { At(index) } else { forward(enabled, index + 1) }
}

backward : List(Bool), U64 -> [None, At(U64)]
backward = |enabled, end| {
    if end == 0 { None }
    else if (List.get(enabled, end - 1) ?? Bool.False) { At(end - 1) }
    else { backward(enabled, end - 1) }
}

expect Focus.is_focused(None) == Bool.False
expect Focus.is_focused(At(2)) == Bool.True
expect Focus.is_at(None, 0) == Bool.False
expect Focus.is_at(At(2), 2) == Bool.True
expect Focus.is_at(At(2), 1) == Bool.False
expect Focus.enabled_count([Bool.False, Bool.True, Bool.False, Bool.True]) == 2
expect Focus.has_enabled([Bool.False, Bool.False]) == Bool.False
expect Focus.has_enabled([Bool.False, Bool.True]) == Bool.True
expect Focus.focus_at([Bool.False, Bool.True, Bool.False], 1) == At(1)
expect Focus.focus_at([Bool.False, Bool.True, Bool.False], 0) == None
expect Focus.focus_at([Bool.False, Bool.True, Bool.False], 9) == None
expect Focus.first_enabled([Bool.False, Bool.True, Bool.True]) == At(1)
expect Focus.last_enabled([Bool.False, Bool.True, Bool.True, Bool.False]) == At(2)
expect Focus.reconcile([Bool.True, Bool.False, Bool.True], At(1)) == At(2)
expect Focus.move([Bool.True, Bool.False, Bool.True], At(2), Next, Bool.True) == At(0)
expect Focus.next([Bool.True, Bool.False, Bool.True], At(0), Bool.False) == At(2)
expect Focus.previous([Bool.True, Bool.False, Bool.True], At(0), Bool.True) == At(2)
expect Focus.disabled_count([Bool.False, Bool.True, Bool.False, Bool.True]) == 2
expect Focus.disabled_count([]) == 0
expect Focus.can_move_next([Bool.True, Bool.False, Bool.True], At(2), Bool.False) == Bool.False
expect Focus.can_move_next([Bool.True, Bool.False, Bool.True], At(2), Bool.True) == Bool.True
expect Focus.can_move_next([Bool.False, Bool.True, Bool.False], At(1), Bool.True) == Bool.False
expect Focus.can_move_previous([Bool.True, Bool.False, Bool.True], At(0), Bool.False) == Bool.False
expect Focus.can_move_previous([Bool.True, Bool.False, Bool.True], At(0), Bool.True) == Bool.True
expect Focus.is_valid_cursor([Bool.False, Bool.True], At(1)) == Bool.True
expect Focus.is_valid_cursor([Bool.False, Bool.True], At(0)) == Bool.False
expect Focus.is_valid_cursor([Bool.False, Bool.True], At(5)) == Bool.False
expect Focus.is_valid_cursor([Bool.False, Bool.True], None) == Bool.False
