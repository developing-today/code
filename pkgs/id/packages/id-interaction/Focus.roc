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

    ## Focus the first enabled control, or `None` when none are enabled.
    first : List(Bool) -> [None, At(U64)]
    first = |enabled| forward(enabled, 0)

    ## Focus the last enabled control, or `None` when none are enabled.
    last : List(Bool) -> [None, At(U64)]
    last = |enabled| backward(enabled, List.len(enabled))

    ## True when at least one control in the mask is enabled.
    has_focusable : List(Bool) -> Bool
    has_focusable = |enabled| match first(enabled) {
        At(_) => Bool.True
        None => Bool.False
    }

    ## True when `current` focuses control `index`.
    is_focused : [None, At(U64)], U64 -> Bool
    is_focused = |current, index| match current {
        At(at) => at == index
        None => Bool.False
    }

    ## Number of enabled controls in the mask.
    enabled_count : List(Bool) -> U64
    enabled_count = |enabled| List.count_if(enabled, |active| active)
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

expect Focus.first([Bool.False, Bool.True, Bool.True]) == At(1)
expect Focus.first([Bool.False, Bool.False]) == None
expect Focus.last([Bool.False, Bool.True, Bool.False]) == At(1)
expect Focus.last([]) == None
expect Focus.has_focusable([Bool.False, Bool.True])
expect !Focus.has_focusable([Bool.False, Bool.False])
expect Focus.is_focused(At(2), 2)
expect !Focus.is_focused(At(1), 2)
expect !Focus.is_focused(None, 0)
expect Focus.enabled_count([Bool.True, Bool.False, Bool.True]) == 2
expect Focus.enabled_count([]) == 0
