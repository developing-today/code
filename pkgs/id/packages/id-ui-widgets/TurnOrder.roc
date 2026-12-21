## Presentation of authoritative encounter order, not a game turn engine.
TurnOrder := {}.{
    Status := [Ready, Waiting, Out].{}
    Entry := { id : Str, label : Str, status : Status }.{}
    Row := { entry : Entry, active : Bool }.{}
    Panel := { round : U64, rows : List(Row), ready : U64 }.{}
    Failure := [BadRound, TooManyEntries, BadEntry, DuplicateId, InvalidActive].{}

    ## Preserve the caller's order, including waiting and out entries.
    ## Nothing is active when active_id is empty. A stale or inactive ID
    ## is rejected rather than moved to the first eligible participant.
    project : U64, List(Entry), Str -> Try(Panel, Failure)
    project = |round, entries, active_id| {
        if round == 0 { Err(Failure.BadRound) }
        else if List.len(entries) > 64 { Err(Failure.TooManyEntries) }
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
}

valid_text : Str, U64 -> Bool
valid_text = |text, limit| List.len(Str.to_utf8(text)) <= limit and Str.trim(text) != ""

ready : TurnOrder.Entry -> Bool
ready = |entry| match entry.status {
    TurnOrder.Status.Ready => Bool.True
    _ => Bool.False
}
