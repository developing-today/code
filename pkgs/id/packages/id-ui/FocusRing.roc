## Pure keyboard, gamepad, and accessibility focus-traversal ring portable across desktop, web, Android, and TUI.
FocusRing := {}.{
    Item := {
        id : Str,
        enabled : Bool,
    }.{}

    State := {
        items : List(Item),
        focused : Str,
    }.{}

    ## Build a focus ring from `items`, automatically focusing the first enabled item if any.
    init : List(Item) -> State
    init = |items| {
        first_enabled = first_enabled_id(items)
        { items: items, focused: first_enabled }
    }

    ## Total items registered in the ring (enabled and disabled).
    len : State -> U64
    len = |state| List.len(state.items)

    ## Count of currently enabled items.
    enabled_count : State -> U64
    enabled_count = |state| {
        List.fold(state.items, 0, |acc, item| if item.enabled { acc + 1 } else { acc })
    }

    ## Currently focused item ID, or `Err(NoFocus)` when no enabled item is focused.
    current : State -> Try(Str, [NoFocus])
    current = |state| {
        if Str.is_empty(state.focused) {
            Err(NoFocus)
        } else {
            Ok(state.focused)
        }
    }

    ## Clear the current focus selection.
    clear_focus : State -> State
    clear_focus = |state| { items: state.items, focused: "" }

    ## True when an item with `id` exists and is enabled.
    is_enabled : State, Str -> Bool
    is_enabled = |state, target_id| {
        List.fold(state.items, Bool.False, |acc, item| acc or (item.id == target_id and item.enabled))
    }

    ## Focus a specific enabled item by ID, returning `Err(NotFocusable)` if missing or disabled.
    focus_id : State, Str -> Try(State, [NotFocusable])
    focus_id = |state, target_id| {
        if Str.is_empty(target_id) or !is_enabled(state, target_id) {
            Err(NotFocusable)
        } else {
            Ok({ items: state.items, focused: target_id })
        }
    }

    ## Move focus forward to the next enabled item, wrapping around to the start.
    next : State -> State
    next = |state| step(state, Bool.True)

    ## Move focus backward to the previous enabled item, wrapping around to the end.
    prev : State -> State
    prev = |state| step(state, Bool.False)

    ## Enable or disable an item by ID. If the focused item becomes disabled, focus moves to the next enabled item.
    set_enabled : State, Str, Bool -> State
    set_enabled = |state, target_id, enabled| {
        var $updated = []
        for item in state.items {
            if item.id == target_id {
                $updated = List.append($updated, { id: item.id, enabled: enabled })
            } else {
                $updated = List.append($updated, item)
            }
        }
        next_state = { items: $updated, focused: state.focused }
        if !enabled and state.focused == target_id {
            step(next_state, Bool.True)
        } else if enabled and Str.is_empty(state.focused) {
            { items: $updated, focused: target_id }
        } else {
            next_state
        }
    }
}

first_enabled_id : List(FocusRing.Item) -> Str
first_enabled_id = |items| {
    var $found = ""
    for item in items {
        if Str.is_empty($found) and item.enabled {
            $found = item.id
        }
    }
    $found
}

step : FocusRing.State, Bool -> FocusRing.State
step = |state, forward| {
    count = List.len(state.items)
    if count == 0 {
        { items: state.items, focused: "" }
    } else {
        var $cur_idx = count
        var $idx = 0
        for item in state.items {
            if item.id == state.focused and $cur_idx == count {
                $cur_idx = $idx
            }
            $idx = $idx + 1
        }
        start_idx = if $cur_idx == count { 0 } else { $cur_idx }
        var $picked = ""
        var $offset = 1
        for _ in state.items {
            if Str.is_empty($picked) {
                probe = if forward {
                    (start_idx + $offset) % count
                } else {
                    (start_idx + count - ($offset % count)) % count
                }
                match List.get(state.items, probe) {
                    Ok(cand) => {
                        if cand.enabled {
                            $picked = cand.id
                        }
                    }
                    Err(_) => {}
                }
            }
            $offset = $offset + 1
        }
        { items: state.items, focused: $picked }
    }
}

expect FocusRing.current(FocusRing.init([])) == Err(NoFocus)
expect {
    ring = FocusRing.init([
        { id: "play", enabled: Bool.True },
        { id: "locked", enabled: Bool.False },
        { id: "settings", enabled: Bool.True },
    ])
    FocusRing.current(ring) == Ok("play")
        and FocusRing.current(FocusRing.next(ring)) == Ok("settings")
        and FocusRing.current(FocusRing.next(FocusRing.next(ring))) == Ok("play")
        and FocusRing.current(FocusRing.prev(ring)) == Ok("settings")
}
expect {
    ring = FocusRing.init([
        { id: "a", enabled: Bool.True },
        { id: "b", enabled: Bool.True },
    ])
    disabled = FocusRing.set_enabled(ring, "a", Bool.False)
    FocusRing.current(disabled) == Ok("b")
        and FocusRing.focus_id(disabled, "a") == Err(NotFocusable)
        and FocusRing.enabled_count(disabled) == 1
}
