import widgets.QuestLog

QuestConsumer := {}.{}

entry : Str, QuestLog.Status, Bool -> QuestLog.Entry
entry = |id, status, pinned| { id, title: id, status, pinned, objectives_done: 1, objectives_total: 2 }

fixtures : List(QuestLog.Entry)
fixtures = [entry("a", QuestLog.Status.Active, Bool.False), entry("b", QuestLog.Status.Done, Bool.True),
    entry("c", QuestLog.Status.Ready, Bool.True), entry("d", QuestLog.Status.Active, Bool.True),
    entry("a", QuestLog.Status.Hidden, Bool.True)]

ids : QuestLog.Page -> List(Str)
ids = |page| List.map(page.rows, |row| row.id)

expect match QuestLog.project(fixtures, QuestLog.Filter.All, 0, 4) {
    Ok(page) => ids(page) == ["b", "c", "d", "a"] and page.current == 3 and page.ready == 1 and
        page.completed == 1 and page.total_matches == 4 and page.remaining == 0
    _ => Bool.False
}

expect match (QuestLog.project(fixtures, QuestLog.Filter.Current, 1, 1),
    QuestLog.project(fixtures, QuestLog.Filter.Completed, 0, 1)) {
    (Ok(window), Ok(history)) => ids(window) == ["d"] and window.remaining == 1 and window.total_matches == 3 and
        ids(history) == ["b"] and history.current == 3 and history.completed == 1
    _ => Bool.False
}

expect match QuestLog.project(fixtures, QuestLog.Filter.All, 18446744073709551615, 64) {
    Ok(page) => ids(page) == [] and page.total_matches == 4 and page.remaining == 0
    _ => Bool.False
}

expect {
    hidden = { ..entry("", QuestLog.Status.Hidden, Bool.False), objectives_done: 255, title: "" }
    match QuestLog.project([hidden], QuestLog.Filter.All, 0, 1) {
        Ok(page) => ids(page) == [] and page.current == 0 and page.completed == 0 and page.ready == 0
        _ => Bool.False
    }
}

expect {
    good = entry("same", QuestLog.Status.Active, Bool.False)
    invalid = { ..good, objectives_done: 3 }
    match (QuestLog.project([invalid], QuestLog.Filter.All, 0, 1),
        QuestLog.project([good, good], QuestLog.Filter.All, 0, 1),
        QuestLog.project(fixtures, QuestLog.Filter.All, 0, 0),
        QuestLog.project(List.repeat(good, 257), QuestLog.Filter.All, 0, 1)) {
        (Err(QuestLog.Failure.BadEntry), Err(QuestLog.Failure.DuplicateId),
            Err(QuestLog.Failure.BadPageSize), Err(QuestLog.Failure.TooManyEntries)) => Bool.True
        _ => Bool.False
    }
}

expect {
    good = entry("good", QuestLog.Status.Active, Bool.False)
    match (QuestLog.project([{ ..good, title: "" }], QuestLog.Filter.All, 0, 1),
        QuestLog.project([entry("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", QuestLog.Status.Done, Bool.False)],
            QuestLog.Filter.Completed, 0, 1)) {
        (Err(QuestLog.Failure.BadEntry), Err(QuestLog.Failure.BadEntry)) => Bool.True
        _ => Bool.False
    }
}

expect match (QuestLog.page_containing(fixtures, QuestLog.Filter.All, "a", 2),
    QuestLog.page_containing(fixtures, QuestLog.Filter.Current, "c", 2),
    QuestLog.page_containing(fixtures, QuestLog.Filter.All, "b", 2)) {
    (Ok(last), Ok(current), Ok(first)) => last.offset == 2 and ids(last.page) == ["d", "a"] and last.page.remaining == 0
        and current.offset == 0 and ids(current.page) == ["c", "d"] and current.page.remaining == 1
        and first.offset == 0 and ids(first.page) == ["b", "c"] and first.page.total_matches == 4
    _ => Bool.False
}

expect {
    hidden = List.append(fixtures, entry("secret", QuestLog.Status.Hidden, Bool.True))
    match (QuestLog.page_containing(hidden, QuestLog.Filter.All, "secret", 2),
        QuestLog.page_containing(hidden, QuestLog.Filter.All, "missing", 2),
        QuestLog.page_containing(hidden, QuestLog.Filter.Completed, "a", 2),
        QuestLog.page_containing(hidden, QuestLog.Filter.All, "a", 0)) {
        (Err(QuestLog.LocateFailure.NotVisible), Err(QuestLog.LocateFailure.NotVisible),
            Err(QuestLog.LocateFailure.NotVisible), Err(QuestLog.LocateFailure.Projection(QuestLog.Failure.BadPageSize))) => Bool.True
        _ => Bool.False
    }
}

indexed_quests : List(QuestLog.Entry)
indexed_quests = [
    { id: "quest-a", title: "A", status: QuestLog.Status.Active, pinned: Bool.False, objectives_done: 0, objectives_total: 1 },
    { id: "quest-b", title: "B", status: QuestLog.Status.Ready, pinned: Bool.True, objectives_done: 1, objectives_total: 1 },
    { id: "quest-c", title: "C", status: QuestLog.Status.Active, pinned: Bool.False, objectives_done: 0, objectives_total: 1 },
    { id: "quest-hidden", title: "Hidden", status: QuestLog.Status.Hidden, pinned: Bool.True, objectives_done: 0, objectives_total: 1 },
]

expect match (
    QuestLog.project_index(indexed_quests, QuestLog.Filter.Current, 0, 2),
    QuestLog.project_index(indexed_quests, QuestLog.Filter.Current, 18446744073709551615, 2),
    QuestLog.project_index(indexed_quests, QuestLog.Filter.Completed, 8, 2),
) {
    (Ok(first_page), Ok(last_page), Ok(empty_page)) =>
        first_page.index == 0 and first_page.offset == 0 and first_page.page_count == 2
        and List.map(first_page.page.rows, |quest| quest.id) == ["quest-b", "quest-a"]
        and QuestLog.has_more(first_page.page)
        and last_page.index == 1 and last_page.offset == 2 and last_page.page_count == 2
        and List.map(last_page.page.rows, |quest| quest.id) == ["quest-c"]
        and !QuestLog.has_more(last_page.page)
        and empty_page.page_count == 0 and empty_page.index == 0 and empty_page.offset == 0
        and QuestLog.is_empty_page(empty_page.page) and empty_page.page.current == 3
    _ => Bool.False
}

expect match (
    QuestLog.project_index(indexed_quests, QuestLog.Filter.All, 0, 0),
    QuestLog.project_index(List.concat(indexed_quests, indexed_quests), QuestLog.Filter.All, 0, 2),
) {
    (Err(QuestLog.Failure.BadPageSize), Err(QuestLog.Failure.DuplicateId)) => Bool.True
    _ => Bool.False
}

expect {
    nav_quest_fixture : List(QuestLog.Entry)
    nav_quest_fixture = [
        { id: "ordinary", title: "Ordinary", status: QuestLog.Status.Active, pinned: Bool.False, objectives_done: 0, objectives_total: 1 },
        { id: "done", title: "Done", status: QuestLog.Status.Done, pinned: Bool.True, objectives_done: 1, objectives_total: 1 },
        { id: "hidden", title: "Hidden", status: QuestLog.Status.Hidden, pinned: Bool.True, objectives_done: 0, objectives_total: 0 },
        { id: "pinned", title: "Pinned", status: QuestLog.Status.Ready, pinned: Bool.True, objectives_done: 1, objectives_total: 1 },
    ]
    match (
        QuestLog.adjacent(nav_quest_fixture, QuestLog.Filter.Current, "pinned", QuestLog.Direction.Next),
        QuestLog.adjacent(nav_quest_fixture, QuestLog.Filter.Current, "ordinary", QuestLog.Direction.Previous),
        QuestLog.adjacent(nav_quest_fixture, QuestLog.Filter.Current, "pinned", QuestLog.Direction.Previous),
        QuestLog.adjacent(nav_quest_fixture, QuestLog.Filter.Current, "ordinary", QuestLog.Direction.Next),
        QuestLog.adjacent(nav_quest_fixture, QuestLog.Filter.Current, "done", QuestLog.Direction.Next),
        QuestLog.adjacent(nav_quest_fixture, QuestLog.Filter.All, "hidden", QuestLog.Direction.Next),
    ) {
        (Ok(nav_second), Ok(nav_first), Err(QuestLog.NavigateFailure.Boundary), Err(QuestLog.NavigateFailure.Boundary),
            Err(QuestLog.NavigateFailure.NotVisible), Err(QuestLog.NavigateFailure.NotVisible)) =>
                nav_second.id == "ordinary" and nav_first.id == "pinned"
        _ => Bool.False
    }
}

quest_navigation_agrees : List(QuestLog.Entry), QuestLog.Filter -> Bool
quest_navigation_agrees = |nav_entries, nav_filter| match QuestLog.project(nav_entries, nav_filter, 0, 64) {
    Err(_) => Bool.False
    Ok(nav_page) => {
        nav_row_ids = ids(nav_page)
        direction_checks = List.map_with_index(nav_row_ids, |anchor_id, nav_index| {
            next_ok = match (List.get(nav_row_ids, nav_index + 1),
                QuestLog.adjacent(nav_entries, nav_filter, anchor_id, QuestLog.Direction.Next)) {
                (Ok(expected_next), Ok(actual_next)) => actual_next.id == expected_next
                (Err(_), Err(QuestLog.NavigateFailure.Boundary)) => Bool.True
                _ => Bool.False
            }
            previous_offset = if nav_index == 0 { List.len(nav_row_ids) } else { nav_index - 1 }
            previous_ok = match (List.get(nav_row_ids, previous_offset),
                QuestLog.adjacent(nav_entries, nav_filter, anchor_id, QuestLog.Direction.Previous)) {
                (Ok(expected_previous), Ok(actual_previous)) => actual_previous.id == expected_previous
                (Err(_), Err(QuestLog.NavigateFailure.Boundary)) => Bool.True
                _ => Bool.False
            }
            next_ok and previous_ok
        })
        List.all(direction_checks, |holds| holds) and List.all(nav_entries, |candidate_entry|
            if List.any(nav_row_ids, |visible_id| visible_id == candidate_entry.id) { Bool.True }
            else { match QuestLog.adjacent(nav_entries, nav_filter, candidate_entry.id, QuestLog.Direction.Next) {
                Err(QuestLog.NavigateFailure.NotVisible) => Bool.True
                _ => Bool.False
            } })
    }
}

expect {
    reversed_quest_fixture = List.fold(fixtures, [], |acc, quest| List.prepend(acc, quest))
    nav_filter_cases = [QuestLog.Filter.All, QuestLog.Filter.Current, QuestLog.Filter.Completed]
    List.all([fixtures, reversed_quest_fixture, []], |nav_entries|
        List.all(nav_filter_cases, |nav_filter| quest_navigation_agrees(nav_entries, nav_filter)))
}

expect match (
    QuestLog.adjacent_page(fixtures, QuestLog.Filter.All, "c", QuestLog.Direction.Next, 2),
    QuestLog.adjacent_page(fixtures, QuestLog.Filter.All, "d", QuestLog.Direction.Previous, 2),
    QuestLog.adjacent_page(fixtures, QuestLog.Filter.All, "b", QuestLog.Direction.Previous, 2),
    QuestLog.adjacent_page(fixtures, QuestLog.Filter.All, "missing", QuestLog.Direction.Next, 2),
    QuestLog.adjacent_page(fixtures, QuestLog.Filter.All, "b", QuestLog.Direction.Next, 0),
) {
    (Ok(next), Ok(prev), Err(QuestLog.NavigateFailure.Boundary),
        Err(QuestLog.NavigateFailure.NotVisible),
        Err(QuestLog.NavigateFailure.Projection(QuestLog.Failure.BadPageSize))) =>
        next.selected.id == "d" and next.offset == 2 and ids(next.page) == ["d", "a"]
            and prev.selected.id == "c" and prev.offset == 0 and ids(prev.page) == ["b", "c"]
    _ => Bool.False
}

## Progress is descriptive; the supplied status controls the ready count.
expect {
    all_checked : QuestLog.Entry
    all_checked = { id: "active", title: "Active", status: QuestLog.Status.Active,
        pinned: Bool.False, objectives_done: 2, objectives_total: 2 }
    no_objectives : QuestLog.Entry
    no_objectives = { id: "ready", title: "Ready", status: QuestLog.Status.Ready,
        pinned: Bool.False, objectives_done: 0, objectives_total: 0 }
    match QuestLog.project([all_checked, no_objectives], QuestLog.Filter.All, 0, 2) {
        Ok(page) => page.ready == 1 and page.current == 2
            and QuestLog.objectives_complete(all_checked) and !QuestLog.objectives_complete(no_objectives)
        _ => Bool.False
    }
}
