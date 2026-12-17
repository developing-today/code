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
