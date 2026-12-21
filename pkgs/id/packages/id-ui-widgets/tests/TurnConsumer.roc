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
