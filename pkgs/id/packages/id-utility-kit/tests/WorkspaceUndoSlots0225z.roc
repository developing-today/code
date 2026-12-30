import util.Workspace

WorkspaceUndoSlots0225z := {}.{}

# Undo/redo tracks active snapshots, rejects empty stacks, and clears redo on new commit.
expect {
    ws0 = Workspace.with_caps({ input: "0", summary: "zero" }, 4, 2)
    empty_guards =
        Workspace.undo(ws0) == Err(NothingToUndo) and
        Workspace.redo(ws0) == Err(NothingToRedo) and
        !Workspace.can_undo(ws0) and
        !Workspace.can_redo(ws0) and
        Workspace.undo_depth(ws0) == 0 and
        Workspace.redo_depth(ws0) == 0

    ws1 = Workspace.commit(ws0, { input: "1", summary: "one" })
    ws2 = Workspace.commit(ws1, { input: "2", summary: "two" })
    ws3 = Workspace.commit(ws2, { input: "3", summary: "three" })
    cap_ok = Workspace.undo_depth(ws3) == 2 and Workspace.can_undo(ws3) and !Workspace.can_redo(ws3)

    roundtrip_ok = match Workspace.undo(ws3) {
        Err(_) => Bool.False
        Ok(u1) =>
            u1.active == { input: "2", summary: "two" } and
            Workspace.undo_depth(u1) == 1 and
            Workspace.redo_depth(u1) == 1 and
            Workspace.can_redo(u1) and
            match Workspace.redo(u1) {
                Err(_) => Bool.False
                Ok(r1) =>
                    r1.active == { input: "3", summary: "three" } and
                    Workspace.redo_depth(r1) == 0 and
                    Workspace.redo(r1) == Err(NothingToRedo)
            } and
            (
                {
                    branched = Workspace.commit(u1, { input: "4", summary: "four" })
                    branched.active == { input: "4", summary: "four" } and
                        !Workspace.can_redo(branched) and
                        Workspace.redo_depth(branched) == 0
                }
            )
    }

    empty_guards and cap_ok and roundtrip_ok
}

# Slot pinning, swap_slots, has_comparison, and clear_slots preserve entries accurately.
expect {
    ws0 = Workspace.initial(4)
    e1 = { seq: 1, label: "A", input: "10", summary: "ten" }
    e2 = { seq: 2, label: "B", input: "20", summary: "twenty" }

    ws1 = Workspace.pin_slot_a(ws0, e1)
    ws2 = Workspace.pin_slot_b(ws1, e2)
    swapped = Workspace.swap_slots(ws2)
    cleared = Workspace.clear_slots(swapped)

    !Workspace.has_comparison(ws0) and
        !Workspace.has_comparison(ws1) and
        Workspace.has_comparison(ws2) and
        swapped.slot_a == Pinned(e2) and
        swapped.slot_b == Pinned(e1) and
        Workspace.has_comparison(swapped) and
        cleared.slot_a == Empty and
        cleared.slot_b == Empty and
        !Workspace.has_comparison(cleared)
}

# History ring buffer honors capacity, exposes latest_entry/find_entry, and clears cleanly.
expect {
    ws0 = Workspace.initial(2)
    ws1 = Workspace.record_entry(ws0, "first", "1", "one")
    ws2 = Workspace.record_entry(ws1, "second", "2", "two")
    ws3 = Workspace.record_entry(ws2, "third", "3", "three")
    cleared = Workspace.clear_history(ws3)

    Workspace.latest_entry(ws0) == Err(EmptyHistory) and
        Workspace.history_count(ws3) == 2 and
        Workspace.find_entry(ws3, 1) == Err(HistoryEntryNotFound) and
        Workspace.find_entry(ws3, 2) == Ok({ seq: 2, label: "second", input: "2", summary: "two" }) and
        Workspace.latest_entry(ws3) == Ok({ seq: 3, label: "third", input: "3", summary: "three" }) and
        Workspace.history_count(cleared) == 0 and
        Workspace.latest_entry(cleared) == Err(EmptyHistory)
}
