import cal.ImportPreview
import cal.Portable
import cal.Agenda
import cal.AgendaText
import cal.Anniversary
import cal.BatchMerge
import cal.EditText
import cal.Icalendar
import cal.Journal
import cal.Merge
import cal.Recurrence

Consumer := {}.{}

next : Try(Recurrence.Date, Recurrence.Failure)
next = Recurrence.next_monthly({ year: 2026, month: 4, day: 30 }, 31, Recurrence.MonthEnd.LastDay)

expect match next {
    Ok(date) => date.year == 2026 and date.month == 5 and date.day == 31
    Err(_) => Bool.False
}

weekdays : List(Recurrence.Weekday)
weekdays = [Recurrence.Weekday.Monday, Recurrence.Weekday.Friday]

weekly_next : Try(Recurrence.Date, Recurrence.WeeklyFailure)
weekly_next = Recurrence.next_weekly({ year: 2026, month: 1, day: 9 }, weekdays)

expect match weekly_next {
    Ok(date) => date.year == 2026 and date.month == 1 and date.day == 12
    Err(_) => Bool.False
}

preview_rule : Recurrence.Rule
preview_rule = Recurrence.Rule.Weekly([Recurrence.Weekday.Monday, Recurrence.Weekday.Friday])

preview_page : Try(Recurrence.Preview, Recurrence.PreviewFailure)
preview_page = Recurrence.preview({ year: 2026, month: 1, day: 9 }, { year: 2026, month: 1, day: 16 }, preview_rule, 1)

expect match preview_page {
    Ok(page) =>
        List.map(page.dates, |date| { year: date.year, month: date.month, day: date.day }) ==
            [{ year: 2026, month: 1, day: 12 }] and page.truncated
    Err(_) => Bool.False
}

journal_edit : Journal.Edit
journal_edit = Journal.Edit.Add({
    id: "renewal",
    title: "Renewal",
    schedule: Journal.Schedule.OneOff({ year: 2027, month: 1, day: 2 }),
})

journal : Try(Journal.State, Journal.ReplayFailure)
journal = Journal.replay([journal_edit])

expect match journal {
    Ok(state) => state.sequence == 1 and List.map(state.events, |event| event.title) == ["Renewal"]
    Err(_) => Bool.False
}

read_agenda : Journal.State -> Try(Agenda.Page, Agenda.Failure)
read_agenda = |state| Agenda.between(state, { year: 2027, month: 1, day: 1 }, { year: 2027, month: 1, day: 2 }, 1)

expect match journal {
    Err(_) => Bool.False
    Ok(state) => match read_agenda(state) {
        Err(_) => Bool.False
        Ok(page) =>
            !page.truncated and List.map(page.entries, |entry| { id: entry.event_id, day: entry.date.day }) ==
                [{ id: "renewal", day: 2 }]
    }
}

agenda_text : Journal.State -> Try(Str, Agenda.Failure)
agenda_text = |state| match read_agenda(state) {
    Err(problem) => Err(problem)
    Ok(page) => Ok(AgendaText.render(page))
}

expect match journal {
    Err(_) => Bool.False
    Ok(state) => match agenda_text(state) {
        Err(_) => Bool.False
        Ok(result) => result == "2027-01-02\n- Renewal"
    }
}

add_from_text : Journal.State -> Try(Journal.State, EditText.Failure)
add_from_text = |state| EditText.apply(state, "add|external|once|2027-01-02|External")

expect match add_from_text(Journal.empty) {
    Err(_) => Bool.False
    Ok(state) => match agenda_text(state) {
        Err(_) => Bool.False
        Ok(result) => state.sequence == 1 and result == "2027-01-02\n- External"
    }
}

annual : Anniversary.Annual
annual = { month: 2, day: 29, feb29: Anniversary.Feb29Policy.Mar1 }

countdown : Try(Anniversary.Countdown, Anniversary.Failure)
countdown = Anniversary.next({ year: 2100, month: 2, day: 27 }, annual)

expect match countdown {
    Err(_) => Bool.False
    Ok(answer) =>
        answer.occurrence.year == 2100 and answer.occurrence.month == 3 and
        answer.occurrence.day == 1 and answer.days == 2
}

external_event : Icalendar.Event
external_event = {
    uid: "renewal-2027", title: "Renewal",
    start: { year: 2027, month: 1, day: 2 },
    end: Icalendar.End.Exclusive({ year: 2027, month: 1, day: 4 }),
}

calendar_file : Try(Str, Icalendar.Failure)
calendar_file = Icalendar.export({ date: { year: 2027, month: 1, day: 1 }, hour: 0, minute: 0, second: 0 }, [external_event])

expect match calendar_file {
    Err(_) => Bool.False
    Ok(result) =>
        Str.starts_with(result, "BEGIN:VCALENDAR\r\n") and
        Str.contains(result, "DTSTAMP:20270101T000000Z\r\nDTSTART;VALUE=DATE:20270102\r\nDTEND;VALUE=DATE:20270104\r\n") and
        Str.ends_with(result, "END:VCALENDAR\r\n")
}

read_calendar : Str -> Try(Icalendar.Imported, Icalendar.ImportFailure)
read_calendar = |text| Icalendar.parse(text)

expect match calendar_file {
    Err(_) => Bool.False
    Ok(text) => match read_calendar(text) {
        Err(_) => Bool.False
        Ok(parsed) => match List.first(parsed.events) {
            Err(_) => Bool.False
            Ok(event) => match event.end {
                Icalendar.End.NoEnd => Bool.False
                Icalendar.End.Exclusive(ending) =>
                    List.len(parsed.events) == 1 and event.uid == "renewal-2027" and event.title == "Renewal" and
                    event.start.day == 2 and ending.day == 4 and parsed.stamp.date.year == 2027
            }
        }
    }
}

origin_event : Journal.Event
origin_event = {
    id: "external", title: "Original",
    schedule: Journal.Schedule.OneOff({ year: 2027, month: 1, day: 2 }),
}

merge_from_caller : Try(Merge.Snapshot, Merge.Conflict)
merge_from_caller = Merge.reconcile(
    Merge.Snapshot.Present(origin_event),
    Merge.Snapshot.Present({ ..origin_event, title: "Updated" }),
    Merge.Snapshot.Present({ ..origin_event, schedule: Journal.Schedule.OneOff({ year: 2027, month: 1, day: 3 }) }),
)

expect match merge_from_caller {
    Ok(Merge.Snapshot.Present(event)) => match event.schedule {
        Journal.Schedule.OneOff(date) => event.id == "external" and event.title == "Updated" and date.day == 3
        _ => Bool.False
    }
    _ => Bool.False
}

merged_snapshot : Try(List(Journal.Event), BatchMerge.Failure)
merged_snapshot = BatchMerge.reconcile(
    [origin_event],
    [{ ..origin_event, title: "Updated" }],
    [origin_event, { ..origin_event, id: "additional", title: "New" }],
)

expect match merged_snapshot {
    Ok(events) =>
        List.map(events, |event| event.id) == ["additional", "external"] and
        List.map(events, |event| event.title) == ["New", "Updated"]
    Err(_) => Bool.False
}

portable_witness : Journal.Event -> Bool
portable_witness = |event| match Journal.apply(Journal.empty, Journal.Edit.Add(event)) {
    Err(_) => Bool.False
    Ok(portable_journal) => match Portable.export({ date: { year: 2026, month: 12, day: 4 }, hour: 9, minute: 31, second: 8 }, portable_journal) {
        Err(_) => Bool.False
        Ok(wire) => match Portable.restore(wire) {
            Err(_) => Bool.False
            Ok(imported) => match List.first(imported.state.events) {
                Ok(restored) => match restored.schedule {
                    Journal.Schedule.OneOff(date) => restored.id == "demo+stable@example" and restored.title == "Demo; café" and
                        date.year == 2027 and date.month == 1 and date.day == 1 and imported.state.sequence == 1 and
                        imported.stamp.hour == 9 and imported.stamp.minute == 31 and imported.stamp.second == 8
                    _ => Bool.False
                }
                Err(_) => Bool.False
            }
        }
    }
}
expect portable_witness({ id: "demo+stable@example", title: "Demo; café", schedule: Journal.Schedule.OneOff({ year: 2027, month: 1, day: 1 }) })

import_preview_witness : Recurrence.Date -> Bool
import_preview_witness = |date| match Journal.replay([
    Journal.Edit.Add({ id: "same", title: "Keep", schedule: Journal.Schedule.OneOff(date) }),
    Journal.Edit.Add({ id: "mismatch", title: "Old", schedule: Journal.Schedule.OneOff(date) }),
    Journal.Edit.Add({ id: "absent-from-wire", title: "Never delete", schedule: Journal.Schedule.OneOff(date) }),
]) {
    Err(_) => Bool.False
    Ok(local) => match Icalendar.export({ date, hour: 15, minute: 44, second: 0 }, [
        { uid: "new", title: "New event", start: date, end: Icalendar.End.NoEnd },
        { uid: "same", title: "Keep", start: date, end: Icalendar.End.NoEnd },
        { uid: "mismatch", title: "Changed", start: date, end: Icalendar.End.NoEnd },
    ]) {
        Err(_) => Bool.False
        Ok(wire) => match ImportPreview.preview(local, wire) {
            Err(_) => Bool.False
            Ok(plan) => match (List.get(plan.rows, 0), List.get(plan.rows, 1), List.get(plan.rows, 2)) {
                (Ok(ImportPreview.Row.Addition(new_event)), Ok(ImportPreview.Row.Unchanged("same")), Ok(ImportPreview.Row.Conflicted(change))) =>
                    match (List.first(plan.proposed_additions), List.last(local.events), change.reason) {
                        (Ok(Journal.Edit.Add(proposed)), Ok(unchanged_local), ImportPreview.Conflict.DifferentTitle) =>
                            new_event.id == "new" and proposed.id == "new" and change.id == "mismatch" and
                            unchanged_local.id == "absent-from-wire" and local.sequence == 3 and
                            List.len(plan.rows) == 3 and List.len(plan.proposed_additions) == 1
                        _ => Bool.False
                    }
                _ => Bool.False
            }
        }
    }
}
expect import_preview_witness({ year: 2026, month: 12, day: 9 })

# Oracle: RFC 5545 sections 3.6.2, 3.3.11 and 3.8.1.11. A task without a
# source completion timestamp may carry completed status on its own.
task_stamp : Icalendar.Stamp
task_stamp = { date: { year: 2026, month: 12, day: 10 }, hour: 19, minute: 30, second: 2 }

open_task : Icalendar.Task
open_task = { uid: "abc-1@example.test", title: "Buy milk, cheese", done: Bool.False }

expect match Icalendar.export_tasks(task_stamp, [open_task, { uid: "abc-2@example.test", title: "Call Zoë", done: Bool.True }]) {
    Ok(bytes) => bytes == Str.join_with([
    "BEGIN:VCALENDAR", "PRODID:-//developing.today//ID Calendar//EN", "VERSION:2.0", "CALSCALE:GREGORIAN",
    "BEGIN:VTODO", "UID:abc-1@example.test", "DTSTAMP:20261210T193002Z", "SUMMARY:Buy milk\\, cheese", "STATUS:NEEDS-ACTION", "END:VTODO",
    "BEGIN:VTODO", "UID:abc-2@example.test", "DTSTAMP:20261210T193002Z", "SUMMARY:Call Zoë", "STATUS:COMPLETED", "END:VTODO",
    "END:VCALENDAR", "",
], "\r\n")
    Err(_) => Bool.False
}

expect match Icalendar.export_tasks(task_stamp, [open_task, open_task]) {
    Err(Icalendar.TaskFailure.BadTask({ ordinal, reason: Icalendar.TaskProblem.DuplicateUid })) => ordinal == 2
    _ => Bool.False
}
expect match Icalendar.export_tasks({ ..task_stamp, hour: 24 }, [open_task]) {
    Err(Icalendar.TaskFailure.BadStamp) => Bool.True
    _ => Bool.False
}
expect match Icalendar.export_tasks(task_stamp, []) {
    Err(Icalendar.TaskFailure.EmptyCalendar) => Bool.True
    _ => Bool.False
}
