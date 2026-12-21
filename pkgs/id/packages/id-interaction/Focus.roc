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
