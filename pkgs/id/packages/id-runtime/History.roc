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
    ## Number of earlier snapshots currently stored on the undo stack.
    undo_depth : State -> U64
    undo_depth = |state| List.len(state.past)

    ## Number of later snapshots currently stored on the redo stack.
    redo_depth : State -> U64
    redo_depth = |state| List.len(state.future)

    ## Inspect the most recent undo snapshot without mutating the stack.
    peek_undo : State -> [Empty, Snapshot(Str)]
    peek_undo = |state| match List.last(state.past) {
        Err(_) => Empty
        Ok(previous) => Snapshot(previous)
    }

    ## Inspect the next redo snapshot without mutating the stack.
    peek_redo : State -> [Empty, Snapshot(Str)]
    peek_redo = |state| match List.last(state.future) {
        Err(_) => Empty
        Ok(next) => Snapshot(next)
    }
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
    s = History.start("v0", 3) |> History.push("v1") |> History.push("v2") |> History.undo()
    History.undo_depth(s) == 1 and
    History.redo_depth(s) == 1 and
    History.redo(s).current == "v2" and
    History.redo_depth(History.redo(s)) == 0
    undo_ok = match History.peek_undo(s) {
        Snapshot("v0") => Bool.True
        _ => Bool.False
    }
    redo_ok = match History.peek_redo(s) {
        Snapshot("v2") => Bool.True
        _ => Bool.False
    }
    History.undo_depth(s) == 1 and History.redo_depth(s) == 1 and undo_ok and redo_ok
}

expect {
    empty = History.start("only", 2)
    u_empty = match History.peek_undo(empty) {
        Empty => Bool.True
        _ => Bool.False
    }
    r_empty = match History.peek_redo(empty) {
        Empty => Bool.True
        _ => Bool.False
    }
    History.undo_depth(empty) == 0 and History.redo_depth(empty) == 0 and u_empty and r_empty
}
