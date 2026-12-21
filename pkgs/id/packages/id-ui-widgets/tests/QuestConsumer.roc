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
