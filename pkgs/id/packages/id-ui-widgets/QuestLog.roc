## The host decides visibility; this pure projector omits hidden entries.
QuestLog := {}.{
    Status := [Hidden, Active, Ready, Done].{}
    Filter := [Current, Completed, All].{}
    Entry := { id : Str, title : Str, status : Status, pinned : Bool,
        objectives_done : U64, objectives_total : U64 }.{}
    Page := { rows : List(Entry), current : U64, ready : U64, completed : U64,
        total_matches : U64, remaining : U64 }.{}
    Failure := [TooManyEntries, BadPageSize, BadEntry, DuplicateId].{}

    ## Maximum total entries accepted by project.
    max_entries : U64
    max_entries = 256

    ## Maximum rows returned in a single projected page.
    max_page_size : U64
    max_page_size = 64

    ## Keep caller order within pinned and unpinned groups. Counts cover
    ## visible entries irrespective of the filter, offset, or page size.
    project : List(Entry), Filter, U64, U64 -> Try(Page, Failure)
    project = |entries, filter, offset, limit| {
        if List.len(entries) > max_entries { Err(Failure.TooManyEntries) }
        else if limit == 0 or limit > max_page_size { Err(Failure.BadPageSize) }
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

    ## Whether additional matching quests exist beyond this page.
    has_more : Page -> Bool
    has_more = |page| page.remaining > 0

    ## Total non-hidden quests across current and completed buckets.
    visible_total : Page -> U64
    visible_total = |page| page.current + page.completed

    ## Whether the projected page contains no rows.
    is_empty_page : Page -> Bool
    is_empty_page = |page| List.is_empty(page.rows)

    ## Whether an entry has at least one objective and all objectives are complete.
    objectives_complete : Entry -> Bool
    objectives_complete = |entry| entry.objectives_total > 0 and entry.objectives_done == entry.objectives_total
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

expect {
    entries = [
        { id: "q0", title: "Secret", status: QuestLog.Status.Hidden, pinned: Bool.True, objectives_done: 0, objectives_total: 1 },
        { id: "q1", title: "Main", status: QuestLog.Status.Active, pinned: Bool.False, objectives_done: 1, objectives_total: 3 },
        { id: "q2", title: "Pinned", status: QuestLog.Status.Ready, pinned: Bool.True, objectives_done: 2, objectives_total: 2 },
        { id: "q3", title: "Old", status: QuestLog.Status.Done, pinned: Bool.False, objectives_done: 1, objectives_total: 1 },
    ]
    page1 = QuestLog.project(entries, QuestLog.Filter.Current, 0, 1) ?? crash "page1"
    page2 = QuestLog.project(entries, QuestLog.Filter.Current, 1, 1) ?? crash "page2"
    past = QuestLog.project(entries, QuestLog.Filter.Completed, 5, 2) ?? crash "past page"
    first_id = match List.get(page1.rows, 0) {
        Ok(e) => e.id
        Err(_) => ""
    }
    first_done = match List.get(page1.rows, 0) {
        Ok(e) => QuestLog.objectives_complete(e)
        Err(_) => Bool.False
    }
    first_id == "q2"
        and first_done
        and QuestLog.has_more(page1)
        and !QuestLog.has_more(page2)
        and QuestLog.visible_total(page1) == 3
        and page1.ready == 1
        and QuestLog.is_empty_page(past)
        and match QuestLog.project(entries, QuestLog.Filter.All, 0, 0) { Err(QuestLog.Failure.BadPageSize) => Bool.True, _ => Bool.False }
}
