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

    ## Return the ordered list of all enabled control indices in `enabled`.
    enabled_indices : List(Bool) -> List(U64)
    enabled_indices = |enabled| collect_enabled(enabled, 0, [])

    ## Return the 0-based `n`-th enabled control index, or None if fewer than `n + 1` exist.
    nth_enabled : List(Bool), U64 -> [None, At(U64)]
    nth_enabled = |enabled, n| find_nth_enabled(enabled, 0, n)

    ## Map a valid enabled cursor to its 0-based ordinal among enabled controls.
    position_in_enabled : List(Bool), [None, At(U64)] -> [None, At(U64)]
    position_in_enabled = |enabled, current| match current {
        None => None
        At(target) => {
            if !(List.get(enabled, target) ?? Bool.False) {
                None
            } else {
                At(count_enabled_before(enabled, 0, target, 0))
            }
        }
    }

    ## Return Bool.True when every control in `enabled` is enabled (vacuously true when empty).
    all_enabled : List(Bool) -> Bool
    all_enabled = |enabled| List.fold(enabled, Bool.True, |acc, active| acc and active)

    ## Return Bool.True when no control in `enabled` is enabled.
    all_disabled : List(Bool) -> Bool
    all_disabled = |enabled| !Focus.has_enabled(enabled)

    ## Reconcile `current` against `enabled`, falling back to the first enabled control
    ## when no cursor existed.
    ensure_focused : List(Bool), [None, At(U64)] -> [None, At(U64)]
    ensure_focused = |enabled, current| match Focus.reconcile(enabled, current) {
        At(found) => At(found)
        None => Focus.first_enabled(enabled)
    }

    ## Focus `index` when in bounds and enabled, otherwise fall back to the first enabled control.
    focus_or_first : List(Bool), U64 -> [None, At(U64)]
    focus_or_first = |enabled, index| match Focus.focus_at(enabled, index) {
        At(found) => At(found)
        None => Focus.first_enabled(enabled)
    }

    ## Return Bool.True when `current` sits on the first enabled control in `enabled`.
    is_first_enabled : List(Bool), [None, At(U64)] -> Bool
    is_first_enabled = |enabled, current| Focus.is_focused(current) and current == Focus.first_enabled(enabled)

    ## Return Bool.True when `current` sits on the last enabled control in `enabled`.
    is_last_enabled : List(Bool), [None, At(U64)] -> Bool
    is_last_enabled = |enabled, current| Focus.is_focused(current) and current == Focus.last_enabled(enabled)

    ## Focus `index` when in bounds and enabled, otherwise fall back to the last enabled control.
    focus_or_last : List(Bool), U64 -> [None, At(U64)]
    focus_or_last = |enabled, index| match Focus.focus_at(enabled, index) {
        At(found) => At(found)
        None => Focus.last_enabled(enabled)
    }

    ## Advance or retreat focus by `steps` enabled controls in `direction`.
    step_by : List(Bool), [None, At(U64)], U64, [Next, Previous], Bool -> [None, At(U64)]
    step_by = |enabled, current, steps, direction, wrap| step_focus_by(enabled, current, steps, direction, wrap)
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

collect_enabled : List(Bool), U64, List(U64) -> List(U64)
collect_enabled = |enabled, index, acc| match List.get(enabled, index) {
    Err(_) => acc
    Ok(active) => {
        next_acc = if active { List.append(acc, index) } else { acc }
        collect_enabled(enabled, index + 1, next_acc)
    }
}

find_nth_enabled : List(Bool), U64, U64 -> [None, At(U64)]
find_nth_enabled = |enabled, index, remaining| match List.get(enabled, index) {
    Err(_) => None
    Ok(active) => {
        if active {
            if remaining == 0 { At(index) }
            else { find_nth_enabled(enabled, index + 1, remaining - 1) }
        } else {
            find_nth_enabled(enabled, index + 1, remaining)
        }
    }
}

count_enabled_before : List(Bool), U64, U64, U64 -> U64
count_enabled_before = |enabled, index, target, acc| {
    if index >= target { acc }
    else {
        next_acc = if (List.get(enabled, index) ?? Bool.False) { acc + 1 } else { acc }
        count_enabled_before(enabled, index + 1, target, next_acc)
    }
}

step_focus_by : List(Bool), [None, At(U64)], U64, [Next, Previous], Bool -> [None, At(U64)]
step_focus_by = |enabled, current, remaining, direction, wrap| {
    if remaining == 0 {
        current
    } else {
        next_cursor = match direction {
            Next => Focus.move(enabled, current, Next, wrap)
            Previous => Focus.move(enabled, current, Previous, wrap)
        }
        step_focus_by(enabled, next_cursor, remaining - 1, direction, wrap)
    }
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
expect Focus.enabled_indices([Bool.False, Bool.True, Bool.False, Bool.True]) == [1, 3]
expect Focus.enabled_indices([Bool.False, Bool.False]) == []
expect Focus.nth_enabled([Bool.False, Bool.True, Bool.False, Bool.True], 0) == At(1)
expect Focus.nth_enabled([Bool.False, Bool.True, Bool.False, Bool.True], 1) == At(3)
expect Focus.nth_enabled([Bool.False, Bool.True, Bool.False, Bool.True], 2) == None
expect Focus.position_in_enabled([Bool.False, Bool.True, Bool.False, Bool.True], At(3)) == At(1)
expect Focus.position_in_enabled([Bool.False, Bool.True, Bool.False, Bool.True], At(0)) == None
expect Focus.position_in_enabled([Bool.False, Bool.True, Bool.False, Bool.True], None) == None
expect Focus.all_enabled([]) == Bool.True
expect Focus.all_enabled([Bool.True, Bool.True]) == Bool.True
expect Focus.all_enabled([Bool.True, Bool.False]) == Bool.False
expect Focus.all_disabled([]) == Bool.True
expect Focus.all_disabled([Bool.False, Bool.False]) == Bool.True
expect Focus.all_disabled([Bool.False, Bool.True]) == Bool.False
expect Focus.ensure_focused([Bool.False, Bool.True, Bool.True], None) == At(1)
expect Focus.ensure_focused([Bool.False, Bool.True, Bool.True], At(2)) == At(2)
expect Focus.ensure_focused([Bool.False, Bool.False], None) == None
expect Focus.focus_or_first([Bool.False, Bool.True, Bool.True], 2) == At(2)
expect Focus.focus_or_first([Bool.False, Bool.True, Bool.True], 0) == At(1)
expect Focus.focus_or_first([Bool.False, Bool.False], 0) == None
expect Focus.is_first_enabled([Bool.False, Bool.True, Bool.True], At(1)) == Bool.True
expect Focus.is_first_enabled([Bool.False, Bool.True, Bool.True], At(2)) == Bool.False
expect Focus.is_first_enabled([Bool.False, Bool.False], None) == Bool.False
expect Focus.is_last_enabled([Bool.False, Bool.True, Bool.True, Bool.False], At(2)) == Bool.True
expect Focus.is_last_enabled([Bool.False, Bool.True, Bool.True, Bool.False], At(1)) == Bool.False
expect Focus.is_last_enabled([Bool.False, Bool.False], None) == Bool.False
expect Focus.focus_or_last([Bool.False, Bool.True, Bool.True, Bool.False], 1) == At(1)
expect Focus.focus_or_last([Bool.False, Bool.True, Bool.True, Bool.False], 0) == At(2)
expect Focus.focus_or_last([Bool.False, Bool.False], 0) == None
expect Focus.step_by([Bool.True, Bool.False, Bool.True, Bool.True], At(0), 2, Next, Bool.False) == At(3)
expect Focus.step_by([Bool.True, Bool.False, Bool.True, Bool.True], At(3), 2, Previous, Bool.False) == At(0)
expect Focus.step_by([Bool.True, Bool.False, Bool.True, Bool.True], At(0), 0, Next, Bool.False) == At(0)
expect Focus.step_by([Bool.True, Bool.False, Bool.True, Bool.True], At(3), 1, Next, Bool.True) == At(0)
