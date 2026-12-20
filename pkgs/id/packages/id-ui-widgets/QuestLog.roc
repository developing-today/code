## The host decides visibility; this pure projector omits hidden entries.
QuestLog := {}.{
    Status := [Hidden, Active, Ready, Done].{}
    Filter := [Current, Completed, All].{}
    Entry := { id : Str, title : Str, status : Status, pinned : Bool,
        objectives_done : U64, objectives_total : U64 }.{}
    Page := { rows : List(Entry), current : U64, ready : U64, completed : U64,
        total_matches : U64, remaining : U64 }.{}
    Failure := [TooManyEntries, BadPageSize, BadEntry, DuplicateId].{}

    ## Keep caller order within pinned and unpinned groups. Counts cover
    ## visible entries irrespective of the filter, offset, or page size.
    project : List(Entry), Filter, U64, U64 -> Try(Page, Failure)
    project = |entries, filter, offset, limit| {
        if List.len(entries) > 256 { Err(Failure.TooManyEntries) }
        else if limit == 0 or limit > 64 { Err(Failure.BadPageSize) }
        else {
            visible = List.keep_if(entries, |entry| match entry.status {
                Status.Hidden => Bool.False
                _ => Bool.True
            })
            if List.any(visible, |entry| !valid(entry)) { Err(Failure.BadEntry) }
            else {
                ids = List.fold(visible, Dict.empty(), |seen, entry| Dict.insert(seen, entry.id, Bool.True))
                if Dict.len(ids) != List.len(visible) { Err(Failure.DuplicateId) }
                else {
                    current = List.len(List.keep_if(visible, |entry| is_current(entry.status)))
                    ready = List.len(List.keep_if(visible, |entry| match entry.status {
                        Status.Ready => Bool.True
                        _ => Bool.False
                    }))
                    matches = List.keep_if(visible, |entry| match filter {
                        Filter.All => Bool.True
                        Filter.Current => is_current(entry.status)
                        Filter.Completed => !is_current(entry.status)
                    })
                    total_matches = List.len(matches)
                    start = if offset > total_matches { total_matches } else { offset }
                    pinned = List.keep_if(matches, |entry| entry.pinned)
                    ordinary = List.keep_if(matches, |entry| !entry.pinned)
                    ordered = List.concat(pinned, ordinary)
                    rows = List.take_first(List.drop_first(ordered, start), limit)
                    Ok({ rows, current, ready, completed: List.len(visible) - current, total_matches,
                        remaining: total_matches - start - List.len(rows) })
                }
            }
        }
    }
}

is_current : QuestLog.Status -> Bool
is_current = |status| match status {
    QuestLog.Status.Active | QuestLog.Status.Ready => Bool.True
    _ => Bool.False
}

valid : QuestLog.Entry -> Bool
valid = |entry| {
    id_bytes = List.len(Str.to_utf8(entry.id))
    title_bytes = List.len(Str.to_utf8(entry.title))
    id_bytes > 0 and id_bytes <= 64 and title_bytes > 0 and title_bytes <= 160 and
        entry.objectives_total <= 99 and entry.objectives_done <= entry.objectives_total
}
