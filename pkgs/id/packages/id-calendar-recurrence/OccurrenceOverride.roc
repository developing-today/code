## Apply explicit single-instance changes to one already materialized
## recurrence series. The recurrence ID is the original occurrence's start
## in the caller's minute index, not the moved start. No wire-format parsing,
## date expansion, persistence, or cross-series UID resolution happens here.
OccurrenceOverride := {}.{
    Occurrence : { recurrence_id : U64, start : U64, duration : U64, summary : Str }
    Replacement : { start : U64, duration : U64, summary : Str }
    Change : { recurrence_id : U64, action : [Cancel, Replace(Replacement)] }

    ## Up to 366 base entries and 366 explicit changes. The caller must
    ## compose RRULE/RDATE/EXDATE first. A change referring to an excluded
    ## or unknown identity is rejected, as is a duplicate identity. Two
    ## distinct instances may move to the same start without conflating them.
    apply : List(Occurrence), List(Change) -> Try(List(Occurrence), [TooMany, InvalidOccurrence, DuplicateIdentity, UnknownIdentity])
    apply = |base, changes| {
        if List.len(base) > 366 or List.len(changes) > 366 {
            Err(TooMany)
        } else if !List.all(base, |entry| entry.recurrence_id == entry.start and valid_range(entry.start, entry.duration)) {
            Err(InvalidOccurrence)
        } else if has_duplicates(List.map(base, |e| e.recurrence_id)) or has_duplicates(List.map(changes, |c| c.recurrence_id)) {
            Err(DuplicateIdentity)
        } else if !List.all(changes, |c| List.any(base, |e| e.recurrence_id == c.recurrence_id)) {
            Err(UnknownIdentity)
        } else if !List.all(changes, |c| match c.action {
            Cancel => Bool.True
            Replace(entry) => valid_range(entry.start, entry.duration)
        }) {
            Err(InvalidOccurrence)
        } else {
            kept = List.fold(base, [], |out, occurrence| {
                match List.find_first(changes, |c| c.recurrence_id == occurrence.recurrence_id) {
                    Err(_) => List.append(out, occurrence)
                    Ok(change) => match change.action {
                        Cancel => out
                        Replace(entry) => List.append(out, { recurrence_id: occurrence.recurrence_id, start: entry.start, duration: entry.duration, summary: entry.summary })
                    }
                }
            })
            Ok(List.sort_with(kept, |a, b| {
                if a.start < b.start { Before }
                else if a.start > b.start { After }
                else if a.recurrence_id < b.recurrence_id { Before }
                else if a.recurrence_id > b.recurrence_id { After }
                else { Same }
            }))
        }
    }

    valid_range : U64, U64 -> Bool
    valid_range = |start, duration| duration > 0 and duration <= 18446744073709551615 - start

    has_duplicates : List(U64) -> Bool
    has_duplicates = |ids| List.fold(ids, { seen: [], duplicate: Bool.False }, |state, id| {
        if state.duplicate or List.any(state.seen, |previous| previous == id) {
            { ..state, duplicate: Bool.True }
        } else {
            { seen: List.append(state.seen, id), duplicate: Bool.False }
        }
    }).duplicate
}
