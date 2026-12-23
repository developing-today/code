## Maintain bounded undo and redo stacks of immutable text or serialized snapshots.
History := {}.{
    State := { current : Str, past : List(Str), future : List(Str), capacity : U64 }.{}

    ## Capacity excludes the current snapshot. Zero disables history.
    start : Str, U64 -> State
    start = |initial, capacity| { current: initial, past: [], future: [], capacity }

    ## True when at least one earlier snapshot is available for undo.
    can_undo : State -> Bool
    can_undo = |state| !List.is_empty(state.past)

    ## True when at least one later snapshot is available for redo.
    can_redo : State -> Bool
    can_redo = |state| !List.is_empty(state.future)

    ## Drop undo and redo stacks while keeping the current snapshot and capacity.
    clear : State -> State
    clear = |state| { ..state, past: [], future: [] }

    ## Identical snapshots are no-ops and preserve redo after an undo.
    push : State, Str -> State
    push = |state, snapshot| {
        if state.current == snapshot { state }
        else if state.capacity == 0 { start(snapshot, 0) }
        else {
            retained = if List.len(state.past) >= state.capacity {
                List.drop_first(state.past, (List.len(state.past) - state.capacity) + 1)
            } else { state.past }
            { ..state, past: List.append(retained, state.current), current: snapshot, future: [] }
        }
    }

    undo : State -> State
    undo = |state| match List.last(state.past) {
        Err(_) => state
        Ok(previous) => {
            ..state,
            current: previous,
            past: List.drop_last(state.past, 1),
            future: List.append(state.future, state.current),
        }
    }

    redo : State -> State
    redo = |state| match List.last(state.future) {
        Err(_) => state
        Ok(next) => {
            ..state,
            current: next,
            past: List.append(state.past, state.current),
            future: List.drop_last(state.future, 1),
        }
    }

    ## Number of earlier snapshots currently available for undo.
    undo_depth : State -> U64
    undo_depth = |state| List.len(state.past)

    ## Number of undone snapshots currently available for redo.
    redo_depth : State -> U64
    redo_depth = |state| List.len(state.future)

    ## True when neither undo nor redo history contains any snapshots.
    is_empty : State -> Bool
    is_empty = |state| List.is_empty(state.past) and List.is_empty(state.future)
}

expect {
    s0 = History.start("v0", 2)
    !History.can_undo(s0) and !History.can_redo(s0)
}

expect {
    s1 = History.start("v0", 2) |> History.push("v1") |> History.push("v2") |> History.push("v3")
    s1.current == "v3" and s1.past == ["v1", "v2"] and History.can_undo(s1) and !History.can_redo(s1)
}

expect {
    s2 = History.start("v0", 2) |> History.push("v1") |> History.undo()
    s2.current == "v0" and !History.can_undo(s2) and History.can_redo(s2) and History.clear(s2).future == []
}

expect {
    s0 = History.start("v0", 3)
    s1 = s0 |> History.push("v1") |> History.push("v2") |> History.undo()
    History.is_empty(s0) and
        !History.is_empty(s1) and
        History.undo_depth(s1) == 1 and
        History.redo_depth(s1) == 1 and
        History.is_empty(History.clear(s1))
}
