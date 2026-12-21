import Icalendar
import Journal
import Portable
import Recurrence

## Read-only preview for a trusted local journal and checked single-day wire.
## Only incoming IDs generate rows, in wire order. A missing incoming ID
## never proposes a delete. Conflicts are display evidence, never edits.
ImportPreview := {}.{
    Conflict := [LocalRecurrence, DifferentTitle, DifferentDate, DifferentTitleAndDate].{}
    Row := [Addition(Journal.Event), Unchanged(Str), Conflicted({
        id : Str, existing : Journal.Event, incoming : Journal.Event, reason : Conflict,
    })].{}
    Plan := { stamp : Icalendar.Stamp, rows : List(Row), proposed_additions : List(Journal.Edit) }.{}

    preview : Journal.State, Str -> Try(Plan, Portable.ImportFailure)
    preview = |local, wire| match Portable.restore(wire) {
        Err(problem) => Err(problem)
        Ok(imported) => {
            # Portable.restore guarantees one-off incoming events; build rows
            # before projecting nonconflicting, ordered additions.
            matches = matching_events(local.events, imported.state.events)
            rows = List.map(imported.state.events, |event| classify(matches, event))
            proposed_additions = List.fold(rows, [], |edits, row| match row {
                Row.Addition(event) => List.append(edits, Journal.Edit.Add(event))
                _ => edits
            })
            Ok({ stamp: imported.stamp, rows, proposed_additions })
        }
    }
}

# Index only IDs named by the portable transfer, never the whole journal.
# Keep the first local match, as in the original lookup.
matching_events : List(Journal.Event), List(Journal.Event) -> Dict(Str, Journal.Event)
matching_events = |local, incoming| {
    if List.is_empty(incoming) { Dict.empty() }
    else {
        wanted = Dict.from_list(List.map(incoming, |event| (event.id, Bool.True)))
        List.fold(local, Dict.empty(), |found, event| {
            if Dict.contains(wanted, event.id) and !Dict.contains(found, event.id) {
                Dict.insert(found, event.id, event)
            } else { found }
        })
    }
}

normalized : Str -> Str
normalized = |title| Str.join_with(Str.split_on(Str.join_with(Str.split_on(title, "\r\n"), "\n"), "\r"), "\n")

same_date : Recurrence.Date, Recurrence.Date -> Bool
same_date = |a, b| a.year == b.year and a.month == b.month and a.day == b.day

conflict : Journal.Event, Journal.Event, ImportPreview.Conflict -> ImportPreview.Row
conflict = |existing, incoming, reason| ImportPreview.Row.Conflicted({ id: incoming.id, existing, incoming, reason })

classify : Dict(Str, Journal.Event), Journal.Event -> ImportPreview.Row
classify = |local, incoming| match Dict.get(local, incoming.id) {
    Err(_) => ImportPreview.Row.Addition(incoming)
    Ok(existing) => match (existing.schedule, incoming.schedule) {
        (Journal.Schedule.OneOff(before), Journal.Schedule.OneOff(after_day)) => {
            title_same = normalized(existing.title) == incoming.title
            date_same = same_date(before, after_day)
            if title_same and date_same { ImportPreview.Row.Unchanged(incoming.id) }
            else if title_same { conflict(existing, incoming, ImportPreview.Conflict.DifferentDate) }
            else if date_same { conflict(existing, incoming, ImportPreview.Conflict.DifferentTitle) }
            else { conflict(existing, incoming, ImportPreview.Conflict.DifferentTitleAndDate) }
        }
        # A restored portable event is single-day; never replace recurrence.
        _ => conflict(existing, incoming, ImportPreview.Conflict.LocalRecurrence)
    }
}

stamp : Icalendar.Stamp
stamp = { date: { year: 2026, month: 12, day: 4 }, hour: 9, minute: 18, second: 5 }
day : Recurrence.Date
day = { year: 2026, month: 12, day: 5 }
next : Recurrence.Date
next = { year: 2026, month: 12, day: 6 }
entry : Str, Str, Recurrence.Date -> Journal.Event
entry = |id, title, date| { id, title, schedule: Journal.Schedule.OneOff(date) }

fixture : List(Journal.Edit), List(Icalendar.Event) -> Bool
fixture = |edits, incoming_events| match Journal.replay(edits) {
    Err(_) => Bool.False
    Ok(local) => match Icalendar.export(stamp, incoming_events) {
        Err(_) => Bool.False
        Ok(wire) => match ImportPreview.preview(local, wire) {
            Err(_) => Bool.False
            Ok(plan) => match (List.get(plan.rows, 0), List.get(plan.rows, 1), List.get(plan.rows, 2), List.get(plan.rows, 3)) {
                (Ok(ImportPreview.Row.Unchanged("same")), Ok(ImportPreview.Row.Addition(added)),
                    Ok(ImportPreview.Row.Conflicted(title_changed)), Ok(ImportPreview.Row.Conflicted(recurring))) =>
                    match (title_changed.reason, recurring.reason, List.first(plan.proposed_additions), List.last(local.events)) {
                        (ImportPreview.Conflict.DifferentTitle, ImportPreview.Conflict.LocalRecurrence,
                            Ok(Journal.Edit.Add(proposed)), Ok(local_only)) =>
                            List.len(plan.rows) == 4 and List.len(plan.proposed_additions) == 1 and local.sequence == 4 and
                            proposed.id == "new" and added.id == "new" and proposed.title == "Café" and
                            title_changed.id == "change" and title_changed.existing.title == "Old title" and
                            title_changed.incoming.title == "New title" and recurring.id == "repeat" and
                            local_only.id == "local-only" and local_only.title == "Keep" and plan.stamp.second == 5
                        _ => Bool.False
                    }
                _ => Bool.False
            }
        }
    }
}
expect fixture([
    Journal.Edit.Add(entry("same", "A\r\nB", day)),
    Journal.Edit.Add(entry("change", "Old title", day)),
    Journal.Edit.Add({ id: "repeat", title: "Repeat", schedule: Journal.Schedule.Repeating({ start: day, rule: Recurrence.Rule.Weekly([Recurrence.Weekday.Saturday]) }) }),
    Journal.Edit.Add(entry("local-only", "Keep", day)),
], [
    { uid: "same", title: "A\nB", start: day, end: Icalendar.End.Exclusive(next) },
    { uid: "new", title: "Café", start: day, end: Icalendar.End.NoEnd },
    { uid: "change", title: "New title", start: day, end: Icalendar.End.NoEnd },
    { uid: "repeat", title: "Repeat", start: day, end: Icalendar.End.NoEnd },
])

date_conflict : Recurrence.Date, Str, ImportPreview.Conflict -> Bool
date_conflict = |local_date, remote_title, expected| match Journal.apply(Journal.empty, Journal.Edit.Add(entry("id", "same", local_date))) {
    Err(_) => Bool.False
    Ok(local) => match Icalendar.export(stamp, [{ uid: "id", title: remote_title, start: next, end: Icalendar.End.NoEnd }]) {
        Err(_) => Bool.False
        Ok(wire) => match ImportPreview.preview(local, wire) {
            Err(_) => Bool.False
            Ok(plan) => match List.first(plan.rows) {
                Ok(ImportPreview.Row.Conflicted(row)) => match (row.reason, expected) {
                    (ImportPreview.Conflict.DifferentDate, ImportPreview.Conflict.DifferentDate) |
                    (ImportPreview.Conflict.DifferentTitleAndDate, ImportPreview.Conflict.DifferentTitleAndDate) =>
                        List.is_empty(plan.proposed_additions)
                    _ => Bool.False
                }
                _ => Bool.False
            }
        }
    }
}
expect date_conflict(day, "same", ImportPreview.Conflict.DifferentDate)
expect date_conflict(day, "changed", ImportPreview.Conflict.DifferentTitleAndDate)

expect match ImportPreview.preview(Journal.empty, "bad frame") {
    Err(Portable.ImportFailure.Profile(_)) => Bool.True
    _ => Bool.False
}

expect match Icalendar.export(stamp, [{
    uid: "long", title: "Two days", start: day, end: Icalendar.End.Exclusive({ year: 2026, month: 12, day: 7 }),
}]) {
    Err(_) => Bool.False
    Ok(wire) => match ImportPreview.preview(Journal.empty, wire) {
        Err(Portable.ImportFailure.MultiDay(1)) => Bool.True
        _ => Bool.False
    }
}


index_fixture : List(Journal.Event), List(Journal.Event) -> Bool
index_fixture = |local, incoming| {
    found = matching_events(local, incoming)
    match (Dict.get(found, "keep"), Dict.get(found, "unrelated"), Dict.get(found, "missing")) {
        (Ok(kept), Err(_), Err(_)) => kept.title == "First"
        _ => Bool.False
    }
}
expect index_fixture(
    [entry("unrelated", "Skip", day), entry("keep", "First", day), entry("keep", "Later", next)],
    [entry("missing", "New", day), entry("keep", "Wire", day)],
)
