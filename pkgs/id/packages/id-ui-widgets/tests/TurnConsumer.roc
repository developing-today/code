import widgets.TurnOrder

TurnConsumer := {}.{}

first : TurnOrder.Entry
first = { id: "z", label: "Warden", status: TurnOrder.Status.Ready }

second : TurnOrder.Entry
second = { id: "a", label: "Scout", status: TurnOrder.Status.Waiting }

third : TurnOrder.Entry
third = { id: "t", label: "Herald", status: TurnOrder.Status.Ready }

fourth : TurnOrder.Entry
fourth = { id: "b", label: "Guard", status: TurnOrder.Status.Out }

roster = [first, second, third, fourth]

expect match TurnOrder.project(3, roster, "t") {
    Ok(panel) => panel.round == 3 and panel.ready == 2 and
        List.map(panel.rows, |row| row.entry.id) == ["z", "a", "t", "b"] and
        List.map(panel.rows, |row| row.active) == [Bool.False, Bool.False, Bool.True, Bool.False]
    Err(_) => Bool.False
}

expect match (TurnOrder.project(8, roster, ""), TurnOrder.project(1, [], "")) {
    (Ok(panel), Ok(empty)) => panel.ready == 2 and
        !List.any(panel.rows, |row| row.active) and List.len(empty.rows) == 0 and empty.ready == 0
    _ => Bool.False
}

expect match (TurnOrder.project(1, roster, "missing"), TurnOrder.project(1, roster, "a"),
    TurnOrder.project(1, roster, "b"), TurnOrder.project(1, [], "z")) {
    (Err(TurnOrder.Failure.InvalidActive), Err(TurnOrder.Failure.InvalidActive),
        Err(TurnOrder.Failure.InvalidActive), Err(TurnOrder.Failure.InvalidActive)) => Bool.True
    _ => Bool.False
}

expect match (TurnOrder.project(0, roster, ""), TurnOrder.project(1, [first, first], ""),
    TurnOrder.project(1, [{ ..first, label: " " }], "")) {
    (Err(TurnOrder.Failure.BadRound), Err(TurnOrder.Failure.DuplicateId), Err(TurnOrder.Failure.BadEntry)) => Bool.True
    _ => Bool.False
}

expect {
    large = List.map_with_index(List.repeat(Bool.True, 64), |_, i| { ..first, id: U64.to_str(i) })
    match (TurnOrder.project(1, large, "63"), TurnOrder.project(1, List.append(large, first), "")) {
        (Ok(panel), Err(TurnOrder.Failure.TooManyEntries)) => panel.ready == 64 and
            (match List.get(panel.rows, 63) {
                Ok(row) => row.active and row.entry.id == "63"
                Err(_) => Bool.False
            })
        _ => Bool.False
    }
}

expect match TurnOrder.project(2, [{ ..third, status: TurnOrder.Status.Out }, second], "") {
    Ok(panel) => panel.ready == 0 and List.len(panel.rows) == 2
    Err(_) => Bool.False
}

expect {
    preview_roster = List.append(roster, { ..first, id: "last", label: "Last" })
    match (TurnOrder.project(3, preview_roster, "t"), TurnOrder.project(3, preview_roster, "last"),
        TurnOrder.project(3, preview_roster, "")) {
        (Ok(active_mid), Ok(active_end), Ok(idle_preview)) =>
            List.map(TurnOrder.upcoming_ready(active_mid), |e| e.id) == ["last", "z"]
            and List.map(TurnOrder.upcoming_ready(active_end), |e| e.id) == ["z", "t"]
            and List.map(TurnOrder.upcoming_ready(idle_preview), |e| e.id) == ["z", "t", "last"]
        _ => Bool.False
    }
}

expect match (TurnOrder.project(1, [first, second], "z"), TurnOrder.project(1, [], "")) {
    (Ok(solo), Ok(nobody)) => List.is_empty(TurnOrder.upcoming_ready(solo))
        and List.is_empty(TurnOrder.upcoming_ready(nobody))
    _ => Bool.False
}
