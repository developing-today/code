## Compact component storage for bounded caller-owned integer keys.
## Dense iteration order can change on removal. Key generations are external.
SparseSet(a) := { sparse : List(U64), keys : List(U64), items : List(a), capacity : U64 }.{
    ## The sparse key range is 0..key_limit, excluding key_limit.
    ## Up to 65,536 keys are supported. Capacity cannot exceed key_limit.
    empty : U64, U64 -> Try(SparseSet(a), [InvalidLimits])
    empty = |key_limit, capacity| {
        if key_limit == 0 or key_limit > 65536 or capacity > key_limit {
            Err(InvalidLimits)
        } else {
            Ok({
                sparse: List.repeat(0, key_limit),
                keys: List.with_capacity(capacity),
                items: List.with_capacity(capacity),
                capacity: capacity,
            })
        }
    }

    len : SparseSet(a) -> U64
    len = |store| List.len(store.keys)

    ## Hard upper bound on sparse key range supported by empty.
    max_key_limit : U64
    max_key_limit = 65536

    ## Configured exclusive upper bound on sparse keys (0..key_limit).
    key_limit : SparseSet(a) -> U64
    key_limit = |store| List.len(store.sparse)

    ## Configured maximum number of dense components stored simultaneously.
    capacity : SparseSet(a) -> U64
    capacity = |store| store.capacity

    ## Whether the sparse set currently holds zero components.
    is_empty : SparseSet(a) -> Bool
    is_empty = |store| len(store) == 0

    ## Whether inserting a new key would fail with Full.
    is_full : SparseSet(a) -> Bool
    is_full = |store| len(store) >= store.capacity

    ## Remaining free component slots before capacity is reached.
    remaining_capacity : SparseSet(a) -> U64
    remaining_capacity = |store|
        if len(store) < store.capacity { store.capacity - len(store) } else { 0 }

    ## Total membership check: Bool.True iff key is in range and currently present.
    contains : SparseSet(a), U64 -> Bool
    contains = |store, key| match List.get(store.sparse, key) {
        Ok(encoded) => encoded != 0
        Err(_) => Bool.False
    }

    ## Parallel dense sequences. Removals fill a hole with the last entry.
    dense_keys : SparseSet(a) -> List(U64)
    dense_keys = |store| store.keys

    dense_items : SparseSet(a) -> List(a)
    dense_items = |store| store.items

    ## Export stable key/value rows for caller-owned snapshots. Sparse key
    ## order, not dense insertion/swap order, defines the result. The scan is
    ## bounded by key_limit and the caller controls maximum allocated rows.
    ordered_entries : SparseSet(a), U64 -> Try(List({ key : U64, value : a }), [OverSnapshotBudget, InvalidStore])
    ordered_entries = |store, max_rows| {
        size = len(store)
        if size > max_rows {
            Err(OverSnapshotBudget)
        } else if size == 0 {
            Ok([])
        } else {
            collected = List.fold_with_index(store.sparse, Ok(List.with_capacity(size)), |result, encoded, key| match result {
                Err(InvalidStore) => Err(InvalidStore)
                Ok(rows) =>
                    if encoded == 0 { Ok(rows) }
                    else {
                        match List.get(store.items, encoded - 1) {
                            Err(_) => Err(InvalidStore)
                            Ok(value) => Ok(List.append(rows, { key, value }))
                        }
                    }
            })
            match collected {
                Ok(rows) => Ok(rows)
                Err(InvalidStore) => Err(InvalidStore)
            }
        }
    }

    ## Read one stable ascending page from an inclusive sparse key. The
    ## cursor points to the first unreturned occupied key, not a dense slot.
    ## Continue on the same immutable snapshot; this is not a version token.
    ordered_page : SparseSet(a), U64, U64 -> Try(
        { rows : List({ key : U64, value : a }), next : Try(U64, [End]) },
        [ZeroPageBudget, InvalidStore])
    ordered_page = |store, from_key, max_rows|
        ordered_page_in(store, from_key, List.len(store.sparse), max_rows)

    ## Restrict both rows and continuation to [from_key, until_key).
    ## An empty/inverted window has no rows, and zero page budget still refuses.
    ordered_page_in : SparseSet(a), U64, U64, U64 -> Try(
        { rows : List({ key : U64, value : a }), next : Try(U64, [End]) },
        [ZeroPageBudget, InvalidStore])
    ordered_page_in = |store, from_key, until_key, max_rows| {
        size = len(store)
        if max_rows == 0 {
            Err(ZeroPageBudget)
        } else if size == 0 or from_key >= until_key {
            Ok({ rows: [], next: Err(End) })
        } else {
            page_rows = if max_rows < size { max_rows } else { size }
            match collect_page(store, from_key, until_key, page_rows, List.with_capacity(page_rows)) {
                Ok(page) => Ok(page)
                Err(InvalidStore) => Err(InvalidStore)
            }
        }
    }

    collect_page : SparseSet(a), U64, U64, U64, List({ key : U64, value : a }) -> Try(
        { rows : List({ key : U64, value : a }), next : Try(U64, [End]) }, [InvalidStore])
    collect_page = |store, key, until_key, max_rows, rows| {
        if key >= until_key {
            Ok({ rows, next: Err(End) })
        } else {
            match List.get(store.sparse, key) {
                Err(_) => Ok({ rows, next: Err(End) })
                Ok(0) => collect_page(store, key + 1, until_key, max_rows, rows)
                Ok(encoded) =>
                    if List.len(rows) == max_rows {
                        Ok({ rows, next: Ok(key) })
                    } else {
                        match List.get(store.items, encoded - 1) {
                            Err(_) => Err(InvalidStore)
                            Ok(value) => collect_page(store, key + 1, until_key, max_rows, List.append(rows, { key, value }))
                        }
                    }
            }
        }
    }

    get : SparseSet(a), U64 -> Try(a, [Outside, Missing])
    get = |store, key| match List.get(store.sparse, key) {
        Err(_) => Err(Outside)
        Ok(0) => Err(Missing)
        Ok(encoded) => match List.get(store.items, encoded - 1) {
            Err(_) => Err(Missing)
            Ok(value) => Ok(value)
        }
    }

    ## Replacement of an existing key consumes no additional capacity
    ## and leaves its dense position unchanged.
    put : SparseSet(a), U64, a -> Try(SparseSet(a), [Outside, Full])
    put = |store, key, value| match List.get(store.sparse, key) {
        Err(_) => Err(Outside)
        Ok(0) =>
            if len(store) >= store.capacity { Err(Full) }
            else {
                match List.set(store.sparse, key, len(store) + 1) {
                    Err(_) => Err(Outside)
                    Ok(sparse) => Ok({ ..store, sparse, keys: List.append(store.keys, key), items: List.append(store.items, value) })
                }
            }
        Ok(encoded) => match List.set(store.items, encoded - 1, value) {
            Err(_) => Err(Outside)
            Ok(items) => Ok({ ..store, items })
        }
    }

    ## Exchange values without moving keys or allocating either component.
    ## Both keys must exist, even when they are the same.
    swap_values : SparseSet(a), U64, U64 -> Try(SparseSet(a), [Outside, Missing])
    swap_values = |store, first, second| match List.get(store.sparse, first) {
        Err(_) => Err(Outside)
        Ok(0) => Err(Missing)
        Ok(a) => match List.get(store.sparse, second) {
            Err(_) => Err(Outside)
            Ok(0) => Err(Missing)
            Ok(b) => match List.swap(store.items, a - 1, b - 1) {
                Err(_) => Err(Missing)
                Ok(items) => Ok({ ..store, items })
            }
        }
    }

    ## Remove a component and return its value. A non-last removal
    ## repairs the moved key's sparse index before returning.
    remove : SparseSet(a), U64 -> Try({ store : SparseSet(a), value : a }, [Outside, Missing])
    remove = |store, key| match List.get(store.sparse, key) {
        Err(_) => Err(Outside)
        Ok(0) => Err(Missing)
        Ok(encoded) => remove_dense(store, key, encoded)
    }

    remove_dense : SparseSet(a), U64, U64 -> Try({ store : SparseSet(a), value : a }, [Outside, Missing])
    remove_dense = |store, key, encoded| {
        at = encoded - 1
        size = len(store)
        if size == 0 or at >= size {
            Err(Missing)
        } else {
            last = size - 1
            match (List.get(store.items, at), List.last(store.keys), List.swap(store.keys, at, last), List.swap(store.items, at, last)) {
                (Ok(value), Ok(moved), Ok(swapped_keys), Ok(swapped_items)) => {
                    fix_slot = if at == last { Ok(store.sparse) } else { List.set(store.sparse, moved, encoded) }
                    match fix_slot {
                        Err(_) => Err(Outside)
                        Ok(fixed_slots) => match List.set(fixed_slots, key, 0) {
                            Err(_) => Err(Outside)
                            Ok(sparse) => Ok({
                                store: { ..store, sparse, keys: List.drop_last(swapped_keys, 1), items: List.drop_last(swapped_items, 1) },
                                value: value,
                            })
                        }
                    }
                }
                _ => Err(Missing)
            }
        }
    }
}

expect {
    s0 = SparseSet.empty(8, 2) ?? crash "valid limits"
    s1 = SparseSet.put(s0, 3, "alpha") ?? crash "insert first"
    s2 = SparseSet.put(s1, 6, "beta") ?? crash "insert second"
    removed = SparseSet.remove(s2, 3) ?? crash "remove first"
    SparseSet.max_key_limit == 65536
        and SparseSet.key_limit(s0) == 8
        and SparseSet.capacity(s0) == 2
        and SparseSet.is_empty(s0)
        and !SparseSet.is_full(s0)
        and SparseSet.remaining_capacity(s0) == 2
        and !SparseSet.contains(s0, 3)
        and SparseSet.contains(s1, 3)
        and !SparseSet.contains(s1, 99)
        and SparseSet.is_full(s2)
        and SparseSet.remaining_capacity(s2) == 0
        and removed.value == "alpha"
        and !SparseSet.contains(removed.store, 3)
        and SparseSet.contains(removed.store, 6)
        and SparseSet.remaining_capacity(removed.store) == 1
}
