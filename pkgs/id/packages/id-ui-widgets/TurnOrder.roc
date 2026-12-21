## Presentation of authoritative encounter order, not a game turn engine.
TurnOrder := {}.{
    Status := [Ready, Waiting, Out].{}
    Entry := { id : Str, label : Str, status : Status }.{}
    Row := { entry : Entry, active : Bool }.{}
    Panel := { round : U64, rows : List(Row), ready : U64 }.{}
    Failure := [BadRound, TooManyEntries, BadEntry, DuplicateId, InvalidActive].{}

    ## Maximum participants accepted in one turn-order panel.
    max_entries : U64
    max_entries = 64

    ## Preserve the caller's order, including waiting and out entries.
    ## Nothing is active when active_id is empty. A stale or inactive ID
    ## is rejected rather than moved to the first eligible participant.
    project : U64, List(Entry), Str -> Try(Panel, Failure)
    project = |round, entries, active_id| {
        if round == 0 { Err(Failure.BadRound) }
        else if List.len(entries) > max_entries { Err(Failure.TooManyEntries) }
        else if List.any(entries, |entry| !valid_text(entry.id, 48) or !valid_text(entry.label, 160)) { Err(Failure.BadEntry) }
        else {
            seen = List.fold(entries, Dict.empty(), |ids, entry| Dict.insert(ids, entry.id, Bool.True))
            if Dict.len(seen) != List.len(entries) { Err(Failure.DuplicateId) }
            else if active_id != "" and !List.any(entries, |entry| entry.id == active_id and ready(entry)) {
                Err(Failure.InvalidActive)
            } else {
                Ok({ round, rows: List.map(entries, |entry| { entry, active: entry.id == active_id }),
                    ready: List.len(List.keep_if(entries, ready)) })
            }
        }
    }

    ## Whether any participant row is currently active.
    has_active : Panel -> Bool
    has_active = |panel| List.any(panel.rows, |row| row.active)

    ## Return the active participant entry, or NoActive when no row is active.
    active_entry : Panel -> Try(Entry, [NoActive])
    active_entry = |panel| {
        List.fold_until(panel.rows, Err(NoActive), |_, row| {
            if row.active { Break(Ok(row.entry)) } else { Continue(Err(NoActive)) }
        })
    }

    ## Ready entries after the active row, followed by Ready rows before it.
    ## For an idle panel retain display order. This does not advance a turn.
    upcoming_ready : Panel -> List(Entry)
    upcoming_ready = |panel| {
        size = List.len(panel.rows)
        indexed = List.map_with_index(panel.rows, |row, at| { row, at })
        active_at = List.fold_until(indexed, size, |_, item|
            if item.row.active { Break(item.at) } else { Continue(size) })
        ordered = if active_at == size { panel.rows }
            else { List.concat(List.drop_first(panel.rows, active_at + 1), List.take_first(panel.rows, active_at)) }
        List.map(List.keep_if(ordered, |row| !row.active and ready(row.entry)), |row| row.entry)
    }

    ## Number of participants currently waiting for their turn.
    waiting_count : Panel -> U64
    waiting_count = |panel| List.len(List.keep_if(panel.rows, |row| match row.entry.status {
        Status.Waiting => Bool.True
        _ => Bool.False
    }))

    ## Number of participants out of the encounter.
    out_count : Panel -> U64
    out_count = |panel| List.len(List.keep_if(panel.rows, |row| match row.entry.status {
        Status.Out => Bool.True
        _ => Bool.False
    }))
}

valid_text : Str, U64 -> Bool
valid_text = |text, limit| List.len(Str.to_utf8(text)) <= limit and Str.trim(text) != ""

ready : TurnOrder.Entry -> Bool
ready = |entry| match entry.status {
    TurnOrder.Status.Ready => Bool.True
    _ => Bool.False
}

expect {
    entries = [
        { id: "hero", label: "Hero", status: TurnOrder.Status.Ready },
        { id: "mage", label: "Mage", status: TurnOrder.Status.Waiting },
        { id: "goblin", label: "Goblin", status: TurnOrder.Status.Out },
    ]
    panel = TurnOrder.project(1, entries, "hero") ?? crash "active panel"
    idle = TurnOrder.project(2, entries, "") ?? crash "idle panel"
    TurnOrder.has_active(panel)
        and match TurnOrder.active_entry(panel) {
            Ok(e) => e.id == "hero"
            Err(_) => Bool.False
        }
        and panel.ready == 1
        and TurnOrder.waiting_count(panel) == 1
        and TurnOrder.out_count(panel) == 1
        and !TurnOrder.has_active(idle)
        and match TurnOrder.active_entry(idle) { Err(NoActive) => Bool.True, _ => Bool.False }
        and match TurnOrder.project(1, entries, "mage") { Err(TurnOrder.Failure.InvalidActive) => Bool.True, _ => Bool.False }
        and match TurnOrder.project(0, entries, "") { Err(TurnOrder.Failure.BadRound) => Bool.True, _ => Bool.False }
}
