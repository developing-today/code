import Icalendar
import Journal
import Recurrence

## Pure snapshot portability for validated journal states, not an edit-log
## serialization. Stable IDs are used byte-for-byte as iCalendar UIDs.
## CRLF/CR in titles normalize to LF via Icalendar's existing TEXT codec.
## Import always starts a new Journal; sequence/history are not exported.
Portable := {}.{
    ExportFailure := [RecurringEvent(U64), UnsupportedUid(U64), Profile(Icalendar.Failure)].{}
    ImportFailure := [Profile(Icalendar.ImportFailure), MultiDay(U64), InvalidDate(U64), JournalRefused(Journal.ReplayFailure)].{}
    Imported := { stamp : Icalendar.Stamp, state : Journal.State }.{}

    export : Icalendar.Stamp, Journal.State -> Try(Str, ExportFailure)
    export = |stamp, state| {
        if List.len(state.events) > 128 { Err(ExportFailure.Profile(Icalendar.Failure.TooManyEvents)) }
        else match to_events(state.events, 0, []) {
            Err(problem) => Err(problem)
            Ok(events) => match Icalendar.export(stamp, events) {
                Err(problem) => Err(ExportFailure.Profile(problem))
                Ok(text) => Ok(text)
            }
        }
    }

    ## Validate and preview a complete snapshot. No partial state escapes.
    ## Missing DTEND and a next-day exclusive DTEND both mean one day.
    restore : Str -> Try(Imported, ImportFailure)
    restore = |text| match Icalendar.parse(text) {
        Err(problem) => Err(ImportFailure.Profile(problem))
        Ok(snapshot) => match to_edits(snapshot.events, 0, []) {
            Err(problem) => Err(problem)
            Ok(edits) => match Journal.replay(edits) {
                Err(problem) => Err(ImportFailure.JournalRefused(problem))
                Ok(state) => Ok({ stamp: snapshot.stamp, state })
            }
        }
    }
}

# Mirror the profile's opaque UID alphabet. Check in journal order so the
# first unsupported UID or recurring event is reported without rewriting it.
profile_uid : Str -> Bool
profile_uid = |uid| {
    width = Str.count_utf8_bytes(uid)
    width >= 1 and width <= 128 and List.all(Str.to_utf8(uid), |byte|
        (byte >= 48 and byte <= 57) or (byte >= 65 and byte <= 90) or
        (byte >= 97 and byte <= 122) or byte == 45 or byte == 46 or byte == 64 or byte == 95 or byte == 43)
}

to_events : List(Journal.Event), U64, List(Icalendar.Event) -> Try(List(Icalendar.Event), Portable.ExportFailure)
to_events = |events, index, acc| match List.get(events, index) {
    Err(_) => Ok(acc)
    Ok(event) => if !profile_uid(event.id) { Err(Portable.ExportFailure.UnsupportedUid(index + 1)) }
        else match event.schedule {
            Journal.Schedule.Repeating(_) => Err(Portable.ExportFailure.RecurringEvent(index + 1))
            Journal.Schedule.OneOff(day) => to_events(events, index + 1, List.append(acc, {
                uid: event.id, title: event.title, start: day, end: Icalendar.End.NoEnd,
            }))
        }
}

one_day : Icalendar.Event, U64 -> Try(Journal.Edit, Portable.ImportFailure)
one_day = |event, ordinal| {
    edit = Journal.Edit.Add({ id: event.uid, title: event.title, schedule: Journal.Schedule.OneOff(event.start) })
    match event.end {
        Icalendar.End.NoEnd => Ok(edit)
        Icalendar.End.Exclusive(ending) => match (Recurrence.day_index(event.start), Recurrence.day_index(ending)) {
            (Ok(first), Ok(boundary)) =>
                if boundary == first + 1 { Ok(edit) } else { Err(Portable.ImportFailure.MultiDay(ordinal)) }
            _ => Err(Portable.ImportFailure.InvalidDate(ordinal))
        }
    }
}

to_edits : List(Icalendar.Event), U64, List(Journal.Edit) -> Try(List(Journal.Edit), Portable.ImportFailure)
to_edits = |events, index, acc| match List.get(events, index) {
    Err(_) => Ok(acc)
    Ok(event) => match one_day(event, index + 1) {
        Err(problem) => Err(problem)
        Ok(edit) => to_edits(events, index + 1, List.append(acc, edit))
    }
}

stamp_fixture : Icalendar.Stamp
stamp_fixture = { date: { year: 2026, month: 12, day: 4 }, hour: 8, minute: 5, second: 3 }
leap : Recurrence.Date
leap = { year: 2028, month: 2, day: 29 }
single : Journal.Event
single = { id: "stable+first@example", title: "Title, café; note\r\nnext\rline", schedule: Journal.Schedule.OneOff(leap) }
later : Journal.Event
later = { id: "stable.second", title: "Horizon", schedule: Journal.Schedule.OneOff({ year: 9999, month: 12, day: 31 }) }
recurring : Journal.Event
recurring = { id: "repeat", title: "Weekly", schedule: Journal.Schedule.Repeating({ start: leap, rule: Recurrence.Rule.Weekly([Recurrence.Weekday.Tuesday]) }) }

export_edits : List(Journal.Edit) -> Try(Str, Portable.ExportFailure)
export_edits = |edits| match Journal.replay(edits) {
    Ok(state) => Portable.export(stamp_fixture, state)
    Err(_) => Err(Portable.ExportFailure.Profile(Icalendar.Failure.BadStamp))
}

expect match export_edits([Journal.Edit.Add(single), Journal.Edit.Add(later)]) {
    Err(_) => Bool.False
    Ok(wire) => match Portable.restore(wire) {
        Err(_) => Bool.False
        Ok(restored) => match (List.get(restored.state.events, 0), List.get(restored.state.events, 1)) {
            (Ok(first), Ok(last)) => match (first.schedule, last.schedule) {
                (Journal.Schedule.OneOff(start), Journal.Schedule.OneOff(final)) =>
                    restored.state.sequence == 2 and start.year == 2028 and start.month == 2 and start.day == 29 and
                    final.year == 9999 and final.month == 12 and final.day == 31 and
                    first.id == "stable+first@example" and first.title == "Title, café; note\nnext\nline" and
                    last.id == "stable.second" and restored.stamp.date.year == 2026 and
                    restored.stamp.hour == 8 and restored.stamp.minute == 5 and restored.stamp.second == 3 and
                    Str.contains(wire, "DTSTAMP:20261204T080503Z\r\n")
                _ => Bool.False
            }
            _ => Bool.False
        }
    }
}

expect match export_edits([Journal.Edit.Add(single), Journal.Edit.Add(recurring)]) {
    Err(Portable.ExportFailure.RecurringEvent(2)) => Bool.True
    _ => Bool.False
}
expect match export_edits([Journal.Edit.Add({ ..single, id: "bad uid" }), Journal.Edit.Add(recurring)]) {
    Err(Portable.ExportFailure.UnsupportedUid(1)) => Bool.True
    _ => Bool.False
}
expect match Portable.export(stamp_fixture, Journal.empty) {
    Err(Portable.ExportFailure.Profile(Icalendar.Failure.EmptyCalendar)) => Bool.True
    _ => Bool.False
}

wire_restore : Icalendar.End, Str -> Try(Portable.Imported, Portable.ImportFailure)
wire_restore = |ending, title| match Icalendar.export(stamp_fixture, [{ uid: "leap", title, start: leap, end: ending }]) {
    Ok(wire) => Portable.restore(wire)
    Err(_) => Err(Portable.ImportFailure.InvalidDate(1))
}

expect match wire_restore(Icalendar.End.Exclusive({ year: 2028, month: 3, day: 1 }), "Leap day") {
    Ok(restored) => restored.state.sequence == 1 and List.len(restored.state.events) == 1
    Err(_) => Bool.False
}
expect match wire_restore(Icalendar.End.Exclusive({ year: 2028, month: 3, day: 2 }), "Multi-day") {
    Err(Portable.ImportFailure.MultiDay(1)) => Bool.True
    _ => Bool.False
}
expect match wire_restore(Icalendar.End.NoEnd, "   ") {
    Err(Portable.ImportFailure.JournalRefused({ ordinal: 1, reason: Journal.Failure.BlankTitle })) => Bool.True
    _ => Bool.False
}
