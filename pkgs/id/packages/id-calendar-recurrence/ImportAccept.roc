import ImportPreview
import Journal
import Portable
import Recurrence
import Icalendar

## Pure acceptance of explicitly selected portable calendar additions.
## Call with a trusted current Journal. No write/change is made to it.
## A fresh wire preview is required; a previously selected event is matched
## by exact id/title/date, not just by a display label or by its id.
ImportAccept := {}.{
    Failure := [
        TooManySelections, InvalidWire(Portable.ImportFailure), DuplicateSelection(Str),
        NotAnAddition(Str), SelectionChanged(Str),
        JournalRefused({ id : Str, reason : Journal.Failure }),
    ].{}

    Applied := { state : Journal.State, added_ids : List(Str) }.{}

    AcceptedEdits := { state : Journal.State, added_ids : List(Str), edits : List(Journal.Edit) }.{}

    accept : Journal.State, Str, List(Journal.Event) -> Try(Applied, Failure)
    accept = |current, wire, selected| match accept_edits(current, wire, selected) {
        Err(reason) => Err(reason)
        Ok(result) => Ok({ state: result.state, added_ids: result.added_ids })
    }

    ## Produce exactly the additions actually applied, in wire order.
    ## Replaying those edits on the trusted starting journal recreates state.
    ## This does not persist a log or publish a receipt on its own.
    accept_edits : Journal.State, Str, List(Journal.Event) -> Try(AcceptedEdits, Failure)
    accept_edits = |current, wire, selected| {
        if List.len(selected) > 128 { Err(Failure.TooManySelections) }
        else { match ImportPreview.preview(current, wire) {
            Err(reason) => Err(Failure.InvalidWire(reason))
            Ok(fresh) => match validate(index_additions(fresh.proposed_additions), selected, 0, Set.empty()) {
                Err(reason) => Err(reason)
                Ok(ids) => apply_selected(current, fresh.proposed_additions, ids, 0, [], [])
            }
        } }
    }
}

same_date : Recurrence.Date, Recurrence.Date -> Bool
same_date = |a, b| a.year == b.year and a.month == b.month and a.day == b.day

same_addition : Journal.Event, Journal.Event -> Bool
same_addition = |a, b| {
    if a.id != b.id or a.title != b.title { Bool.False }
    else { match (a.schedule, b.schedule) {
        (Journal.Schedule.OneOff(first), Journal.Schedule.OneOff(second)) => same_date(first, second)
        _ => Bool.False
    } }
}

# Fresh additions have unique IDs after the checked portable restore.
index_additions : List(Journal.Edit) -> Dict(Str, Journal.Event)
index_additions = |edits| List.fold(edits, Dict.empty(), |by_id, edit| match edit {
    Journal.Edit.Add(added_event) => Dict.insert(by_id, added_event.id, added_event)
    _ => by_id
})

validate : Dict(Str, Journal.Event), List(Journal.Event), U64, Set(Str) -> Try(Set(Str), ImportAccept.Failure)
validate = |fresh, selected, index, seen| match List.get(selected, index) {
    Err(_) => Ok(seen)
    Ok(pick) =>
        if Set.contains(seen, pick.id) { Err(ImportAccept.Failure.DuplicateSelection(pick.id)) }
        else { match Dict.get(fresh, pick.id) {
            Err(_) => Err(ImportAccept.Failure.NotAnAddition(pick.id))
            Ok(now) =>
                if same_addition(pick, now) { validate(fresh, selected, index + 1, Set.insert(seen, pick.id)) }
                else { Err(ImportAccept.Failure.SelectionChanged(pick.id)) }
        } }
}

apply_selected : Journal.State, List(Journal.Edit), Set(Str), U64, List(Str), List(Journal.Edit) -> Try(ImportAccept.AcceptedEdits, ImportAccept.Failure)
apply_selected = |state, fresh, picks, index, applied, edits| match List.get(fresh, index) {
    Err(_) => Ok({ state, added_ids: applied, edits })
    Ok(Journal.Edit.Add(added_event)) =>
        if !Set.contains(picks, added_event.id) { apply_selected(state, fresh, picks, index + 1, applied, edits) }
        else {
            edit = Journal.Edit.Add(added_event)
            match Journal.apply(state, edit) {
                Err(reason) => Err(ImportAccept.Failure.JournalRefused({ id: added_event.id, reason }))
                Ok(next) => apply_selected(next, fresh, picks, index + 1, List.append(applied, added_event.id), List.append(edits, edit))
            }
        }
    Ok(_) => apply_selected(state, fresh, picks, index + 1, applied, edits)
}

fixture_date : Recurrence.Date
fixture_date = { year: 2027, month: 1, day: 1 }

event : Str, Str -> Journal.Event
event = |id, title| { id, title, schedule: Journal.Schedule.OneOff(fixture_date) }

wire_event : Str, Str -> Icalendar.Event
wire_event = |uid, title| { uid, title, start: fixture_date, end: Icalendar.End.NoEnd }

stamp : Icalendar.Stamp
stamp = { date: { year: 2026, month: 12, day: 4 }, hour: 1, minute: 2, second: 3 }

from_preview : List(ImportPreview.Row) -> List(Journal.Event)
from_preview = |rows| List.fold(rows, [], |acc, row| match row {
    ImportPreview.Row.Addition(added) => List.append(acc, added)
    _ => acc
})

selection_fixture : List(Journal.Edit), List(Icalendar.Event) -> Bool
selection_fixture = |edits, incoming| match Journal.replay(edits) {
    Err(_) => Bool.False
    Ok(original) => match Icalendar.export(stamp, incoming) {
        Err(_) => Bool.False
        Ok(wire) => match ImportPreview.preview(original, wire) {
            Err(_) => Bool.False
            Ok(plan) => match from_preview(plan.rows) {
                [first, second] => match ImportAccept.accept(original, wire, [second, first]) {
                    Err(_) => Bool.False
                    Ok(applied) =>
                        applied.added_ids == ["new-b", "new-a"] and
                        List.map(applied.state.events, |item| item.id) == ["local", "same", "new-b", "new-a"] and
                        List.map(original.events, |item| item.id) == ["local", "same"] and
                        original.sequence == 2 and applied.state.sequence == 4
                }
                _ => Bool.False
            }
        }
    }
}

expect selection_fixture(
    [Journal.Edit.Add(event("local", "Keep")), Journal.Edit.Add(event("same", "Unchanged"))],
    [wire_event("new-b", "B"), wire_event("same", "Unchanged"), wire_event("new-a", "A")],
)

reject_stale_wire : Journal.Event, Icalendar.Event -> Bool
reject_stale_wire = |selected, incoming| match Icalendar.export(stamp, [incoming]) {
    Err(_) => Bool.False
    Ok(wire) => match ImportAccept.accept(Journal.empty, wire, [selected]) {
        Err(ImportAccept.Failure.SelectionChanged(id)) => id == "new"
        _ => Bool.False
    }
}

expect reject_stale_wire(event("new", "Expected"), wire_event("new", "Changed"))
expect reject_stale_wire(event("new", "Expected"), { uid: "new", title: "Expected", start: { year: 2027, month: 1, day: 2 }, end: Icalendar.End.NoEnd })

reject_stale_local : Journal.Event, List(Journal.Edit), List(Icalendar.Event) -> Bool
reject_stale_local = |selected, existing, incoming| match Journal.replay(existing) {
    Err(_) => Bool.False
    Ok(latest) => match Icalendar.export(stamp, incoming) {
        Err(_) => Bool.False
        Ok(wire) => match ImportAccept.accept(latest, wire, [selected]) {
            Err(ImportAccept.Failure.NotAnAddition(id)) => id == "chosen" and latest.sequence == 1
            _ => Bool.False
        }
    }
}

expect reject_stale_local(event("chosen", "Wanted"), [Journal.Edit.Add(event("chosen", "Other author"))], [wire_event("chosen", "Wanted")])
expect reject_stale_local(event("chosen", "Wanted"), [Journal.Edit.Add(event("elsewhere", "Keep"))], [wire_event("another", "Only new")])

reject_duplicate : Journal.Event, Icalendar.Event -> Bool
reject_duplicate = |selected, incoming| match Icalendar.export(stamp, [incoming]) {
    Err(_) => Bool.False
    Ok(wire) => match ImportAccept.accept(Journal.empty, wire, [selected, selected]) {
        Err(ImportAccept.Failure.DuplicateSelection(id)) => id == "chosen"
        _ => Bool.False
    }
}
expect reject_duplicate(event("chosen", "Wanted"), wire_event("chosen", "Wanted"))

empty_selection : Icalendar.Event -> Bool
empty_selection = |incoming| match Icalendar.export(stamp, [incoming]) {
    Err(_) => Bool.False
    Ok(wire) => match ImportAccept.accept(Journal.empty, wire, []) {
        Err(_) => Bool.False
        Ok(applied) => List.is_empty(applied.added_ids) and List.is_empty(applied.state.events) and applied.state.sequence == 0
    }
}
expect empty_selection(wire_event("chosen", "Wanted"))

expect match ImportAccept.accept(Journal.empty, "not a calendar", []) {
    Err(ImportAccept.Failure.InvalidWire(_)) => Bool.True
    _ => Bool.False
}

expect match ImportAccept.accept(Journal.empty, "not a calendar", List.repeat(event("chosen", "Wanted"), 129)) {
    Err(ImportAccept.Failure.TooManySelections) => Bool.True
    _ => Bool.False
}

apply_subset : List(Icalendar.Event), Journal.Event -> Bool
apply_subset = |incoming, only| match Icalendar.export(stamp, incoming) {
    Err(_) => Bool.False
    Ok(wire) => match ImportAccept.accept(Journal.empty, wire, [only]) {
        Err(_) => Bool.False
        Ok(applied) => applied.added_ids == ["take"] and applied.state.sequence == 1 and
            List.map(applied.state.events, |item| item.id) == ["take"]
    }
}

expect apply_subset([wire_event("skip", "Unselected"), wire_event("take", "Selected")], event("take", "Selected"))
