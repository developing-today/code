## Merge typed operation histories by stable identity and deterministic replay order.
OrderedLog := {}.{
    ## Normalize one decoded log, keeping the first value for each identity.
    normalize : List(entry), (entry -> Str), (entry, entry -> Bool) -> List(entry)
    normalize = |entries, key, before| OrderedLog.merge_all([entries], key, before)

    ## Fold arbitrary decoded histories in priority order. Earlier copies win
    ## even if a later entry with the same identity carries another clock.
    merge_all : List(List(entry)), (entry -> Str), (entry, entry -> Bool) -> List(entry)
    merge_all = |histories, key, before| {
        batch = List.fold(histories, { seen: Set.empty(), entries: [], ordered: Bool.True }, |state, history| {
            List.fold(history, state, |acc, item| {
                id = key(item)
                if Set.contains(acc.seen, id) {
                    acc
                } else {
                    ordered = acc.ordered and match List.last(acc.entries) {
                        Err(_) => Bool.True
                        Ok(last) => before(last, item)
                    }
                    { seen: Set.insert(acc.seen, id), entries: List.append(acc.entries, item), ordered }
                }
            })
        })
        if batch.ordered {
            batch.entries
        } else {
            List.sort_with(batch.entries, |a, b| {
                if before(a, b) { Before } else if before(b, a) { After } else { Same }
            })
        }
    }

    ## Highest observed sequence per writer, even for sparse histories.
    ## This is for avoiding ID reuse, never a proof of gap-free delivery.
    high_water : List(entry), (entry -> Str), (entry -> U64) -> Dict(Str, U64)
    high_water = |entries, writer, sequence| {
        List.fold(entries, Dict.empty(), |counts, item| {
            name = writer(item)
            next = sequence(item)
            match Dict.get(counts, name) {
                Ok(prev) => if prev >= next { counts } else { Dict.insert(counts, name, next) }
                Err(_) => Dict.insert(counts, name, next)
            }
        })
    }

    ## Combine two normalized logs. Keep the local copy of each shared ID.
    ## Each input must be unique by key and sorted by the same total order.
    merge : List(entry), List(entry), (entry -> Str), (entry, entry -> Bool) -> List(entry)
    merge = |local, remote, key, before| {
        if List.is_empty(local) { remote }
        else if List.is_empty(remote) { local }
        else {
            known = Set.from_list(List.map(local, key))
            fresh = List.keep_if(remote, |item| !Set.contains(known, key(item)))
            if List.is_empty(fresh) { local }
            else {
                out = List.with_capacity(List.len(local) + List.len(fresh))
                weave(local, fresh, before, 0, 0, out)
            }
        }
    }
}

# Advance an input on every step. Comparisons do not allocate list slices.
weave : List(entry), List(entry), (entry, entry -> Bool), U64, U64, List(entry) -> List(entry)
weave = |local, fresh, before, i, j, out| match (List.get(local, i), List.get(fresh, j)) {
    (Err(_), _) => List.concat(out, List.drop_first(fresh, j))
    (_, Err(_)) => List.concat(out, List.drop_first(local, i))
    (Ok(a), Ok(b)) =>
        if before(a, b) {
            weave(local, fresh, before, i + 1, j, List.append(out, a))
        } else {
            weave(local, fresh, before, i, j + 1, List.append(out, b))
        }
}
