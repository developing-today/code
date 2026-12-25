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

    ## Inspect the most recent undo snapshot without mutating history.
    peek_undo : State -> Try(Str, [Empty])
    peek_undo = |state| match List.last(state.past) {
        Ok(previous) => Ok(previous)
        Err(_) => Err(Empty)
    }

    ## Inspect the next redo snapshot without mutating history.
    peek_redo : State -> Try(Str, [Empty])
    peek_redo = |state| match List.last(state.future) {
        Ok(next) => Ok(next)
        Err(_) => Err(Empty)
    }

    ## Apply up to `steps` undo operations, stopping at the oldest snapshot.
    undo_steps : State, U64 -> State
    undo_steps = |state, steps| {
        if steps == 0 or !can_undo(state) {
            state
        } else {
            undo_steps(undo(state), steps - 1)
        }
    }

    ## Apply up to `steps` redo operations, stopping at the newest snapshot.
    redo_steps : State, U64 -> State
    redo_steps = |state, steps| {
        if steps == 0 or !can_redo(state) {
            state
        } else {
            redo_steps(redo(state), steps - 1)
        }
    }

    ## Total number of retained snapshots including the current snapshot.
    total_entries : State -> U64
    total_entries = |state| 1 + List.len(state.past) + List.len(state.future)

    ## Drop pending redo snapshots while keeping the current snapshot and undo stack.
    clear_redo : State -> State
    clear_redo = |state| { ..state, future: [] }

    ## Replace the current snapshot in place without recording an undo step.
    replace_current : State, Str -> State
    replace_current = |state, snapshot| { ..state, current: snapshot }

    ## Adjust history capacity, dropping the oldest undo entries and furthest redo
    ## entries when shrinking. Setting capacity to `0` clears both stacks.
    resize_capacity : State, U64 -> State
    resize_capacity = |state, new_capacity| {
        if new_capacity == 0 {
            { ..state, capacity: 0, past: [], future: [] }
        } else {
            next_past = if List.len(state.past) > new_capacity {
                List.drop_first(state.past, List.len(state.past) - new_capacity)
            } else { state.past }
            next_future = if List.len(state.future) > new_capacity {
                List.drop_first(state.future, List.len(state.future) - new_capacity)
            } else { state.future }
            { ..state, capacity: new_capacity, past: next_past, future: next_future }
        }
    }

    ## Rewind all the way to the oldest retained snapshot in the undo stack.
    undo_all : State -> State
    undo_all = |state| undo_steps(state, List.len(state.past))

    ## Fast-forward all the way to the newest retained snapshot in the redo stack.
    redo_all : State -> State
    redo_all = |state| redo_steps(state, List.len(state.future))

    ## True when the undo stack has reached or exceeded configured capacity.
    is_at_capacity : State -> Bool
    is_at_capacity = |state| List.len(state.past) >= state.capacity

    ## Number of additional undo entries that fit before oldest snapshots evict.
    remaining_undo_capacity : State -> U64
    remaining_undo_capacity = |state| {
        used = List.len(state.past)
        if state.capacity > used { state.capacity - used } else { 0 }
    }

    ## Drop the undo stack while keeping the current snapshot and pending redo stack.
    clear_undo : State -> State
    clear_undo = |state| { ..state, past: [] }

    ## Oldest retained snapshot in history (first entry of `past`, or `current` when `past` is empty).
    oldest_snapshot : State -> Str
    oldest_snapshot = |state| match List.first(state.past) {
        Ok(first) => first
        Err(_) => state.current
    }

    ## Newest retained snapshot in history (first entry of `future`, or `current` when `future` is empty).
    newest_snapshot : State -> Str
    newest_snapshot = |state| match List.first(state.future) {
        Ok(latest) => latest
        Err(_) => state.current
    }

    ## True when history capacity is zero and snapshots are not retained.
    is_disabled : State -> Bool
    is_disabled = |state| state.capacity == 0

    ## Push a sequence of snapshots in order using `push` semantics.
    push_many : State, List(Str) -> State
    push_many = |state, snapshots| List.fold(snapshots, state, |acc, snap| push(acc, snap))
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
}

expect {
    s = History.start("v0", 3) |> History.push("v1") |> History.push("v2") |> History.undo()
    History.peek_undo(s) == Ok("v0") and
        History.peek_redo(s) == Ok("v2") and
        History.undo_depth(s) == 1 and
        History.redo_depth(s) == 1
}

expect {
    empty = History.start("only", 2)
    History.peek_undo(empty) == Err(Empty) and
        History.peek_redo(empty) == Err(Empty) and
        History.undo_depth(empty) == 0 and
        History.redo_depth(empty) == 0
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

expect {
    s0 = History.start("v0", 4)
    s1 = s0 |> History.push("v1") |> History.push("v2") |> History.push("v3")
    s2 = History.undo_steps(s1, 2)
    s3 = History.redo_steps(s2, 5)
    History.peek_undo(s0) == Err(Empty) and
        History.peek_redo(s0) == Err(Empty) and
        s2.current == "v1" and
        History.peek_undo(s2) == Ok("v0") and
        History.peek_redo(s2) == Ok("v2") and
        s3.current == "v3" and
        !History.can_redo(s3)
}

expect {
    s0 = History.start("v0", 4)
    s1 = s0 |> History.push("v1") |> History.push("v2") |> History.undo()
    s2 = History.clear_redo(s1)
    s3 = History.replace_current(s2, "v1-edited")
    History.total_entries(s0) == 1 and
        History.total_entries(s1) == 3 and
        !History.can_redo(s2) and
        History.undo_depth(s2) == 1 and
        s3.current == "v1-edited" and
        History.undo_depth(s3) == 1
}

expect {
    s1 = History.start("v0", 5) |> History.push("v1") |> History.push("v2") |> History.push("v3") |> History.push("v4")
    shrunk = History.resize_capacity(s1, 2)
    undone = History.undo_steps(s1, 3)
    shrunk_undone = History.resize_capacity(undone, 1)
    disabled = History.resize_capacity(s1, 0)
    shrunk.past == ["v2", "v3"] and
        shrunk.capacity == 2 and
        shrunk_undone.past == ["v0"] and
        shrunk_undone.future == ["v2"] and
        disabled.capacity == 0 and
        History.is_empty(disabled) and
        disabled.current == "v4"
}

expect {
    s1 = History.start("v0", 3) |> History.push("v1") |> History.push("v2") |> History.push("v3")
    rewound = History.undo_all(s1)
    restored = History.redo_all(rewound)
    trimmed = History.clear_undo(History.undo(s1))
    History.is_at_capacity(s1) and
        History.remaining_undo_capacity(s1) == 0 and
        rewound.current == "v0" and
        !History.can_undo(rewound) and
        History.redo_depth(rewound) == 3 and
        History.remaining_undo_capacity(rewound) == 3 and
        restored.current == "v3" and
        !History.can_redo(restored) and
        !History.can_undo(trimmed) and
        History.can_redo(trimmed) and
        trimmed.current == "v2"
}

expect {
    s0 = History.start("v0", 3)
    s1 = History.push_many(s0, ["v1", "v1", "v2", "v3"])
    rewound = History.undo_steps(s1, 2)
    disabled = History.start("only", 0)
    History.oldest_snapshot(s0) == "v0" and
        History.newest_snapshot(s0) == "v0" and
        !History.is_disabled(s0) and
        History.is_disabled(disabled) and
        s1.current == "v3" and
        History.undo_depth(s1) == 3 and
        History.oldest_snapshot(rewound) == "v0" and
        History.newest_snapshot(rewound) == "v3" and
        rewound.current == "v1"
}
