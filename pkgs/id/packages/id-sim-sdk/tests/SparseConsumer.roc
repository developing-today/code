import sim.SparseSet

SparseConsumer := {}.{}

empty_bad = |result| match result {
    Err(InvalidLimits) => Bool.True
    _ => Bool.False
}

expect empty_bad(SparseSet.empty(0, 0)) and empty_bad(SparseSet.empty(4, 5)) and
    empty_bad(SparseSet.empty(65537, 1))

expect match SparseSet.empty(65536, 1) {
    Err(_) => Bool.False
    Ok(store) => match SparseSet.put(store, 65535, "edge") {
        Err(_) => Bool.False
        Ok(filled) => SparseSet.get(filled, 65535) == Ok("edge") and
            SparseSet.get(filled, 65536) == Err(Outside) and SparseSet.get(filled, 0) == Err(Missing)
    }
}

expect match SparseSet.empty(2, 0) {
    Err(_) => Bool.False
    Ok(store) => match SparseSet.put(store, 0, Bool.True) {
        Err(Full) => Bool.True
        _ => Bool.False
    }
}

expect match SparseSet.empty(9, 1) {
    Err(_) => Bool.False
    Ok(store) => match SparseSet.put(store, 8, "old") {
        Err(_) => Bool.False
        Ok(full) => match (SparseSet.put(full, 8, "new"), SparseSet.put(full, 0, "no")) {
            (Ok(updated), Err(Full)) => SparseSet.len(updated) == 1 and SparseSet.dense_keys(updated) == [8] and
                SparseSet.get(updated, 8) == Ok("new") and SparseSet.get(full, 8) == Ok("old")
            _ => Bool.False
        }
    }
}

sample_sparse = || {
    start_sparse = SparseSet.empty(9, 3) ?? crash "valid capacity"
    first_sparse = SparseSet.put(start_sparse, 7, "a") ?? crash "valid key"
    second_sparse = SparseSet.put(first_sparse, 2, "b") ?? crash "valid key"
    SparseSet.put(second_sparse, 4, "c") ?? crash "valid key"
}

expect match SparseSet.remove(sample_sparse(), 7) {
    Err(_) => Bool.False
    Ok(changed) => changed.value == "a" and SparseSet.dense_keys(changed.store) == [4, 2] and
        SparseSet.dense_items(changed.store) == ["c", "b"] and SparseSet.get(changed.store, 4) == Ok("c") and
        SparseSet.get(changed.store, 2) == Ok("b") and SparseSet.get(changed.store, 7) == Err(Missing)
}

expect {
    original_sparse = sample_sparse()
    match SparseSet.remove(original_sparse, 4) {
        Err(_) => Bool.False
        Ok(changed) => match SparseSet.put(changed.store, 4, "replacement") {
            Err(_) => Bool.False
            Ok(reused) => changed.value == "c" and SparseSet.dense_keys(changed.store) == [7, 2] and
                SparseSet.get(reused, 4) == Ok("replacement") and SparseSet.get(original_sparse, 4) == Ok("c")
        }
    }
}

expect match (SparseSet.remove(sample_sparse(), 0), SparseSet.remove(sample_sparse(), 9)) {
    (Err(Missing), Err(Outside)) => Bool.True
    _ => Bool.False
}

expect match SparseSet.ordered_entries(sample_sparse(), 3) {
    Ok(rows) => rows == [{ key: 2, value: "b" }, { key: 4, value: "c" }, { key: 7, value: "a" }]
    _ => Bool.False
}

expect {
    initial = SparseSet.empty(9, 3) ?? crash "valid empty store"
    first = SparseSet.put(initial, 2, "b") ?? crash "valid key"
    second = SparseSet.put(first, 4, "c") ?? crash "valid key"
    reordered = SparseSet.put(second, 7, "a") ?? crash "valid key"
    changed = SparseSet.remove(sample_sparse(), 7) ?? crash "valid removal"
    match (SparseSet.ordered_entries(reordered, 3), SparseSet.ordered_entries(sample_sparse(), 3), SparseSet.ordered_entries(changed.store, 2)) {
        (Ok(left), Ok(right), Ok(rows)) => left == right and rows == [{ key: 2, value: "b" }, { key: 4, value: "c" }]
        _ => Bool.False
    }
}

expect {
    start = SparseSet.empty(65536, 1) ?? crash "valid edge store"
    last = SparseSet.put(start, 65535, 99.U64) ?? crash "last valid key"
    match (SparseSet.ordered_entries(start, 0), SparseSet.ordered_entries(last, 1), SparseSet.ordered_entries(last, 0)) {
        (Ok(empty), Ok(rows), Err(OverSnapshotBudget)) => List.is_empty(empty) and rows == [{ key: 65535, value: 99 }]
        _ => Bool.False
    }
}

expect {
    store = sample_sparse()
    match SparseSet.ordered_page(store, 0, 2) {
        Err(_) => Bool.False
        Ok(first) => match first.next {
            Err(_) => Bool.False
            Ok(cursor) => match SparseSet.ordered_page(store, cursor, 2) {
                Err(_) => Bool.False
                Ok(last) => cursor == 7 and
                    first.rows == [{ key: 2, value: "b" }, { key: 4, value: "c" }] and
                    last.rows == [{ key: 7, value: "a" }] and last.next == Err(End)
            }
        }
    }
}

expect {
    changed = SparseSet.remove(sample_sparse(), 4) ?? crash "valid removal"
    match SparseSet.ordered_page(changed.store, 2, 2) {
        Ok(page) => page.rows == [{ key: 2, value: "b" }, { key: 7, value: "a" }] and page.next == Err(End)
        _ => Bool.False
    }
}

expect {
    start = SparseSet.empty(65536, 1) ?? crash "valid edge store"
    edge = SparseSet.put(start, 65535, "last") ?? crash "last valid key"
    match (SparseSet.ordered_page(edge, 65535, 1), SparseSet.ordered_page(edge, 18446744073709551615, 1)) {
        (Ok(last), Ok(done)) => last.rows == [{ key: 65535, value: "last" }] and last.next == Err(End) and
            List.is_empty(done.rows) and done.next == Err(End)
        _ => Bool.False
    }
}

expect match SparseSet.ordered_page(sample_sparse(), 0, 0) {
    Err(ZeroPageBudget) => Bool.True
    _ => Bool.False
}

expect {
    store = sample_sparse()
    match SparseSet.ordered_page_in(store, 1, 7, 1) {
        Ok(first) => match first.next {
            Ok(cursor) => match SparseSet.ordered_page_in(store, cursor, 7, 1) {
                Ok(final) => first.rows == [{ key: 2, value: "b" }] and cursor == 4 and
                    final.rows == [{ key: 4, value: "c" }] and final.next == Err(End)
                _ => Bool.False
            }
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect match (SparseSet.ordered_page_in(sample_sparse(), 7, 7, 1),
              SparseSet.ordered_page_in(sample_sparse(), 9, 4, 1),
              SparseSet.ordered_page_in(sample_sparse(), 7, 8, 1)) {
    (Ok(empty), Ok(inverted), Ok(last)) => List.is_empty(empty.rows) and List.is_empty(inverted.rows) and
        last.rows == [{ key: 7, value: "a" }] and last.next == Err(End)
    _ => Bool.False
}

expect {
    empty_swap = SparseSet.empty(12, 2) ?? crash "valid store"
    one_swap = SparseSet.put(empty_swap, 7, "left") ?? crash "fits"
    original_swap = SparseSet.put(one_swap, 2, "right") ?? crash "fills"
    match SparseSet.swap_values(original_swap, 7, 2) {
        Ok(swapped) => SparseSet.dense_keys(swapped) == [7, 2] and
            SparseSet.dense_items(swapped) == ["right", "left"] and
            SparseSet.get(swapped, 7) == Ok("right") and SparseSet.get(swapped, 2) == Ok("left") and
            SparseSet.dense_items(original_swap) == ["left", "right"]
        Err(_) => Bool.False
    }
}

expect {
    empty_swap = SparseSet.empty(12, 2) ?? crash "valid store"
    one_swap = SparseSet.put(empty_swap, 7, "value") ?? crash "fits"
    match (SparseSet.swap_values(one_swap, 7, 7), SparseSet.swap_values(one_swap, 2, 2), SparseSet.swap_values(one_swap, 7, 12)) {
        (Ok(same), Err(Missing), Err(Outside)) => SparseSet.dense_items(same) == ["value"]
        _ => Bool.False
    }
}
