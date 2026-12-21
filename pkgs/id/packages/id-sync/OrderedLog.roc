## Merge typed operation histories by stable identity and deterministic replay order.
OrderedLog := {}.{
    ## Normalize one decoded log, keeping the first value for each identity.
    normalize : List(entry), (entry -> Str), (entry, entry -> Bool) -> List(entry)
    normalize = |entries, key, before| OrderedLog.merge_all([entries], key, before)

    ## Fold arbitrary decoded histories in priority order. Earlier copies win
    ## even if a later entry with the same identity carries another clock.
    merge_all : List(List(entry)), (entry -> Str), (entry, entry -> Bool) -> List(entry)
    merge_all = |histories, key, before| {
        # The pinned Wasm compiler can crash lowering Set(Str) with nested
        # histories. A dictionary with a Bool value avoids that failure.
        var $seen = Dict.empty()
        var $entries = []
        var $ordered = Bool.True
        for history in histories {
            for item in history {
                id = key(item)
                if !Dict.contains($seen, id) {
                    if $ordered {
                        $ordered = match List.last($entries) {
                            Err(_) => Bool.True
                            Ok(last) => before(last, item)
                        }
                    }
                    $seen = Dict.insert($seen, id, Bool.True)
                    $entries = List.append($entries, item)
                }
            }
        }
        if $ordered { $entries } else { sorted($entries, before) }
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
            known = Dict.from_list(List.map(local, |item| (key(item), Bool.True)))
            fresh = List.keep_if(remote, |item| !Dict.contains(known, key(item)))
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

# Divide at the midpoint and reuse the same ordered merge for both halves.
sorted : List(entry), (entry, entry -> Bool) -> List(entry)
sorted = |entries, before| {
    size = List.len(entries)
    if size <= 1 { entries }
    else {
        middle = size / 2
        left = sorted(List.take_first(entries, middle), before)
        right = sorted(List.drop_first(entries, middle), before)
        weave(left, right, before, 0, 0, List.with_capacity(size))
    }
}
