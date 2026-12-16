## Maintain bounded undo and redo stacks of immutable text or serialized snapshots.
History := {}.{
    State := { current : Str, past : List(Str), future : List(Str), capacity : U64 }.{}

    ## Capacity excludes the current snapshot. Zero disables history.
    start : Str, U64 -> State
    start = |initial, capacity| { current: initial, past: [], future: [], capacity }

    ## Identical snapshots are no-ops and preserve redo after an undo.
    push : State, Str -> State
    push = |state, snapshot| {
        if state.current == snapshot { state }
        else if state.capacity == 0 { start(snapshot, 0) }
        else {
            retained = if List.len(state.past) == state.capacity {
                List.drop_first(state.past, 1)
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
}
