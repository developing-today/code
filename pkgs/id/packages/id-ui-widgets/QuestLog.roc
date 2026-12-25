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

    ## Maximum UTF-8 byte length for a quest entry ID.
    max_id_bytes : U64
    max_id_bytes = 64

    ## Maximum UTF-8 byte length for a quest entry title.
    max_title_bytes : U64
    max_title_bytes = 160

    ## Maximum total objectives supported per quest entry.
    max_objectives : U64
    max_objectives = 99

    ## Keep caller order within pinned and unpinned groups. Counts cover
    ## visible entries irrespective of the filter, offset, or page size.
    project : List(Entry), Filter, U64, U64 -> Try(Page, Failure)
    project = |entries, filter, offset, limit| match ordered_quests(entries, filter, limit) {
        Err(reason) => Err(reason)
        Ok(ordered) => Ok(project_page(ordered, offset, limit))
    }

    LocatedPage := { offset : U64, page : Page }.{}
    LocateFailure := [Projection(Failure), NotVisible].{}

    ## Locate the regular aligned page containing a visible matching ID.
    ## A hidden, filtered-out, or absent ID returns the same NotVisible result.
    page_containing : List(Entry), Filter, Str, U64 -> Try(LocatedPage, LocateFailure)
    page_containing = |entries, filter, id, limit| match ordered_quests(entries, filter, limit) {
        Err(reason) => Err(LocateFailure.Projection(reason))
        Ok(ordered) => {
            missing = List.len(ordered.matches)
            indexed = List.map_with_index(ordered.matches, |entry, index| { entry, index })
            index = List.fold_until(indexed, missing, |_, row|
                if row.entry.id == id { Break(row.index) } else { Continue(missing) })
            if index == missing { Err(LocateFailure.NotVisible) }
            else {
                offset = (index / limit) * limit
                Ok({ offset, page: project_page(ordered, offset, limit) })
            }
        }
    }

    IndexedPage := { index : U64, page_count : U64, offset : U64, page : Page }.{}

    ## Clamp stale zero-based page indices after filters or data change.
    ## An empty result has zero pages and a canonical index/offset of zero.
    project_index : List(Entry), Filter, U64, U64 -> Try(IndexedPage, Failure)
    project_index = |entries, filter, requested, limit| match ordered_quests(entries, filter, limit) {
        Err(reason) => Err(reason)
        Ok(ordered) => {
            count = List.len(ordered.matches)
            if count == 0 { Ok({ index: 0, page_count: 0, offset: 0, page: project_page(ordered, 0, limit) }) }
            else {
                last_index = (count - 1) / limit
                index = if requested > last_index { last_index } else { requested }
                offset = index * limit
                Ok({ index, page_count: last_index + 1, offset, page: project_page(ordered, offset, limit) })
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
    Direction := [Next, Previous].{}
    NavigateFailure := [Projection(Failure), NotVisible, Boundary].{}

    ## Move to an adjacent filtered entry in projection order. Do not wrap.
    ## Hidden, filtered-out, and absent anchor IDs are indistinguishable.
    adjacent : List(Entry), Filter, Str, Direction -> Try(Entry, NavigateFailure)
    adjacent = |entries, filter, anchor, direction| match ordered_quests(entries, filter, 1) {
        Err(reason) => Err(NavigateFailure.Projection(reason))
        Ok(ordered) => match adjacent_index(ordered.matches, anchor, direction) {
            Ok(row) => Ok(row.entry)
            Err(reason) => Err(reason)
        }
    }

    FocusedPage := { selected : Entry, offset : U64, page : Page }.{}

    ## Navigate and project the containing page from one validated row list.
    ## No wrapping, and hidden or stale selections remain indistinguishable.
    adjacent_page : List(Entry), Filter, Str, Direction, U64 -> Try(FocusedPage, NavigateFailure)
    adjacent_page = |entries, filter, anchor, direction, limit| match ordered_quests(entries, filter, limit) {
        Err(reason) => Err(NavigateFailure.Projection(reason))
        Ok(ordered) => match adjacent_index(ordered.matches, anchor, direction) {
            Err(reason) => Err(reason)
            Ok(row) => {
                offset = (row.index / limit) * limit
                Ok({ selected: row.entry, offset, page: project_page(ordered, offset, limit) })
            }
        }
    }

    ## Number of incomplete objectives remaining for an entry (saturates at zero).
    objectives_remaining : Entry -> U64
    objectives_remaining = |entry|
        if entry.objectives_done >= entry.objectives_total { 0 }
        else { entry.objectives_total - entry.objectives_done }

    ## Integer completion percentage [0, 100] for an entry's objectives.
    progress_percent : Entry -> U64
    progress_percent = |entry|
        if entry.objectives_total == 0 { 0 }
        else if entry.objectives_done >= entry.objectives_total { 100 }
        else { (entry.objectives_done * 100) / entry.objectives_total }

    ## Whether an entry is ready to turn in.
    is_ready : Entry -> Bool
    is_ready = |entry| match entry.status {
        Status.Ready => Bool.True
        _ => Bool.False
    }

    ## Whether an entry is hidden from projection.
    is_hidden : Entry -> Bool
    is_hidden = |entry| match entry.status {
        Status.Hidden => Bool.True
        _ => Bool.False
    }

    ## Count of pinned rows currently displayed on the projected page.
    pinned_count : Page -> U64
    pinned_count = |page| List.len(List.keep_if(page.rows, |entry| entry.pinned))
}

    ## Look up a quest entry by ID within a projected page.
    find_on_page : Page, Str -> Try(Entry, [NotFound])
    find_on_page = |page, id| match List.find_first(page.rows, |entry| entry.id == id) {
        Ok(entry) => Ok(entry)
        Err(_) => Err(NotFound)
    }

    ## Count incomplete objectives remaining on a quest entry.
    remaining_objectives : Entry -> U64
    remaining_objectives = |entry|
        if entry.objectives_done >= entry.objectives_total { 0 } else { entry.objectives_total - entry.objectives_done }

    ## Total number of aligned pages needed to display all matching quests at a given page size.
    total_pages : Page, U64 -> U64
    total_pages = |page, limit|
        if limit == 0 or page.total_matches == 0 { 0 } else { (page.total_matches + limit - 1) / limit }
}

OrderedQuests := { matches : List(QuestLog.Entry), current : U64, ready : U64, completed : U64 }.{}

AdjacentRow := { entry : QuestLog.Entry, index : U64 }.{}

adjacent_index : List(QuestLog.Entry), Str, QuestLog.Direction -> Try(AdjacentRow, QuestLog.NavigateFailure)
adjacent_index = |matches, anchor, direction| {
    count = List.len(matches)
    indexed = List.map_with_index(matches, |entry, i| { entry, i })
    index = List.fold_until(indexed, count, |_, row|
        if row.entry.id == anchor { Break(row.i) } else { Continue(count) })
    if index == count { Err(QuestLog.NavigateFailure.NotVisible) }
    else {
        target = match direction {
            QuestLog.Direction.Next => index + 1
            QuestLog.Direction.Previous => if index == 0 { count } else { index - 1 }
        }
        match List.get(matches, target) {
            Ok(entry) => Ok({ entry, index: target })
            Err(_) => Err(QuestLog.NavigateFailure.Boundary)
        }
    }
}

ordered_quests : List(QuestLog.Entry), QuestLog.Filter, U64 -> Try(OrderedQuests, QuestLog.Failure)
ordered_quests = |entries, filter, limit| {
    if List.len(entries) > QuestLog.max_entries { Err(QuestLog.Failure.TooManyEntries) }
    else if limit == 0 or limit > QuestLog.max_page_size { Err(QuestLog.Failure.BadPageSize) }
    else {
        visible = List.keep_if(entries, |entry| match entry.status {
            QuestLog.Status.Hidden => Bool.False
            _ => Bool.True
        })
        if List.any(visible, |entry| !valid(entry)) { Err(QuestLog.Failure.BadEntry) }
        else {
            ids = List.fold(visible, Dict.empty(), |seen, entry| Dict.insert(seen, entry.id, Bool.True))
            if Dict.len(ids) != List.len(visible) { Err(QuestLog.Failure.DuplicateId) }
            else {
                current = List.len(List.keep_if(visible, |entry| is_current(entry.status)))
                ready = List.len(List.keep_if(visible, |entry| match entry.status {
                    QuestLog.Status.Ready => Bool.True
                    _ => Bool.False
                }))
                matches = List.keep_if(visible, |entry| match filter {
                    QuestLog.Filter.All => Bool.True
                    QuestLog.Filter.Current => is_current(entry.status)
                    QuestLog.Filter.Completed => !is_current(entry.status)
                })
                pinned = List.keep_if(matches, |entry| entry.pinned)
                ordinary = List.keep_if(matches, |entry| !entry.pinned)
                Ok({ matches: List.concat(pinned, ordinary), current, ready, completed: List.len(visible) - current })
            }
        }
    }
}

project_page : OrderedQuests, U64, U64 -> QuestLog.Page
project_page = |ordered, offset, limit| {
    total_matches = List.len(ordered.matches)
    start = if offset > total_matches { total_matches } else { offset }
    rows = List.take_first(List.drop_first(ordered.matches, start), limit)
    { rows, current: ordered.current, ready: ordered.ready, completed: ordered.completed,
        total_matches, remaining: total_matches - start - List.len(rows) }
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

expect {
    secret : QuestLog.Entry
    secret = { id: "q0", title: "Secret", status: QuestLog.Status.Hidden, pinned: Bool.True, objectives_done: 0, objectives_total: 0 }
    active : QuestLog.Entry
    active = { id: "q1", title: "Main", status: QuestLog.Status.Active, pinned: Bool.False, objectives_done: 1, objectives_total: 4 }
    ready : QuestLog.Entry
    ready = { id: "q2", title: "Pinned", status: QuestLog.Status.Ready, pinned: Bool.True, objectives_done: 2, objectives_total: 2 }
    page = QuestLog.project([secret, active, ready], QuestLog.Filter.All, 0, 10) ?? crash "all page"
    QuestLog.is_hidden(secret)
        and !QuestLog.is_ready(secret)
        and QuestLog.progress_percent(secret) == 0
        and QuestLog.objectives_remaining(active) == 3
        and QuestLog.progress_percent(active) == 25
        and QuestLog.is_ready(ready)
        and QuestLog.objectives_remaining(ready) == 0
        and QuestLog.progress_percent(ready) == 100
        and QuestLog.pinned_count(page) == 1
    entries = [
        { id: "q0", title: "Secret", status: QuestLog.Status.Hidden, pinned: Bool.True, objectives_done: 0, objectives_total: 1 },
        { id: "q1", title: "Main", status: QuestLog.Status.Active, pinned: Bool.False, objectives_done: 1, objectives_total: 3 },
        { id: "q2", title: "Pinned", status: QuestLog.Status.Ready, pinned: Bool.True, objectives_done: 2, objectives_total: 2 },
        { id: "q3", title: "Side", status: QuestLog.Status.Active, pinned: Bool.False, objectives_done: 0, objectives_total: 4 },
        { id: "q4", title: "Old", status: QuestLog.Status.Done, pinned: Bool.False, objectives_done: 1, objectives_total: 1 },
    ]
    located = QuestLog.page_containing(entries, QuestLog.Filter.Current, "q3", 2) ?? crash "located q3"
    all_page = QuestLog.project(entries, QuestLog.Filter.All, 0, 2) ?? crash "all_page"
    located.offset == 2
        and QuestLog.pinned_count(all_page) == 1
        and QuestLog.total_pages(all_page, 2) == 2
        and QuestLog.total_pages(all_page, 0) == 0
        and match QuestLog.find_on_page(located.page, "q3") {
            Ok(e) => QuestLog.remaining_objectives(e) == 4
            Err(_) => Bool.False
        }
        and match QuestLog.find_on_page(located.page, "q2") {
            Err(NotFound) => Bool.True
            _ => Bool.False
        }
        and match QuestLog.page_containing(entries, QuestLog.Filter.Current, "q0", 2) {
            Err(QuestLog.LocateFailure.NotVisible) => Bool.True
            _ => Bool.False
        }
        and match QuestLog.page_containing(entries, QuestLog.Filter.Current, "q4", 2) {
            Err(QuestLog.LocateFailure.NotVisible) => Bool.True
            _ => Bool.False
        }
        and match QuestLog.page_containing(entries, QuestLog.Filter.All, "q1", 0) {
            Err(QuestLog.LocateFailure.Projection(QuestLog.Failure.BadPageSize)) => Bool.True
            _ => Bool.False
        }
}

expect {
    secret : QuestLog.Entry
    secret = { id: "q0", title: "Secret", status: QuestLog.Status.Hidden, pinned: Bool.True, objectives_done: 0, objectives_total: 0 }
    active : QuestLog.Entry
    active = { id: "q1", title: "Main", status: QuestLog.Status.Active, pinned: Bool.False, objectives_done: 1, objectives_total: 4 }
    ready : QuestLog.Entry
    ready = { id: "q2", title: "Pinned", status: QuestLog.Status.Ready, pinned: Bool.True, objectives_done: 2, objectives_total: 2 }
    page = QuestLog.project([secret, active, ready], QuestLog.Filter.All, 0, 10) ?? crash "all page"
    QuestLog.is_hidden(secret)
        and !QuestLog.is_ready(secret)
        and QuestLog.progress_percent(secret) == 0
        and QuestLog.objectives_remaining(active) == 3
        and QuestLog.progress_percent(active) == 25
        and QuestLog.is_ready(ready)
        and QuestLog.objectives_remaining(ready) == 0
        and QuestLog.progress_percent(ready) == 100
        and QuestLog.pinned_count(page) == 1
}
