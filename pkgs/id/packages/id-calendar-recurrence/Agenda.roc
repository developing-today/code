import Journal
import Recurrence

## Pure, bounded projection over a state produced by the calendar journal.
Agenda := {}.{
    Entry := { date : Recurrence.Date, event_id : Str, title : Str }.{}
    Page := { entries : List(Entry), truncated : Bool }.{}
    Failure := [InvalidDate, ReversedWindow, InvalidLimit].{}

    between : Journal.State, Recurrence.Date, Recurrence.Date, U64 -> Try(Page, Failure)
    between = |state, after, through, limit| {
        if !Recurrence.is_valid_date(after) or !Recurrence.is_valid_date(through) {
            Err(Failure.InvalidDate)
        } else if stamp(after) > stamp(through) {
            Err(Failure.ReversedWindow)
        } else if limit < 1 or limit > 366 {
            Err(Failure.InvalidLimit)
        } else {
            cursors = List.fold_with_index(state.events, [], |acc, event, index|
                match first_in_window(event.schedule, after, through) {
                    Err(_) => acc
                    Ok(date) => List.append(acc, { event, date, index })
                })
            Ok(collect(cursors, through, limit, []))
        }
    }
}

Cursor : { event : Journal.Event, date : Recurrence.Date, index : U64 }

stamp : Recurrence.Date -> U64
stamp = |date| date.year * 10000 + date.month * 100 + date.day

first_in_window : Journal.Schedule, Recurrence.Date, Recurrence.Date -> Try(Recurrence.Date, {})
first_in_window = |schedule, after, through| match schedule {
    Journal.Schedule.OneOff(date) =>
        if stamp(date) > stamp(after) and stamp(date) <= stamp(through) { Ok(date) } else { Err({}) }
    Journal.Schedule.Repeating(repeating) =>
        if stamp(repeating.start) > stamp(through) {
            Err({})
        } else if stamp(repeating.start) > stamp(after) {
            if Recurrence.occurs_on(repeating.start, repeating.rule) {
                Ok(repeating.start)
            } else {
                next_in_window(repeating.start, through, repeating.rule)
            }
        } else {
            next_in_window(after, through, repeating.rule)
        }
}

next_in_window : Recurrence.Date, Recurrence.Date, Recurrence.Rule -> Try(Recurrence.Date, {})
next_in_window = |after, through, rule| match Recurrence.preview(after, through, rule, 1) {
    Err(_) => Err({})
    Ok(page) => match List.first(page.dates) {
        Err(_) => Err({})
        Ok(date) => Ok(date)
    }
}

earliest : List(Cursor) -> Try(Cursor, {})
earliest = |cursors| List.fold(cursors, Err({}), |selected, candidate|
    match selected {
        Err(_) => Ok(candidate)
        Ok(current) => {
            a = stamp(candidate.date)
            b = stamp(current.date)
            if a < b or (a == b and candidate.index < current.index) { Ok(candidate) } else { selected }
        }
    })

collect : List(Cursor), Recurrence.Date, U64, List(Agenda.Entry) -> Agenda.Page
collect = |cursors, through, remaining, entries| match earliest(cursors) {
    Err(_) => { entries, truncated: Bool.False }
    Ok(cursor) => {
        if remaining == 0 {
            { entries, truncated: Bool.True }
        } else {
            # One in-window frontier per event; advance only the emitted event.
            rest = List.keep_if(cursors, |candidate| candidate.index != cursor.index)
            next_cursors = match cursor.event.schedule {
                Journal.Schedule.OneOff(_) => rest
                Journal.Schedule.Repeating(repeating) => match next_in_window(cursor.date, through, repeating.rule) {
                    Err(_) => rest
                    Ok(date) => List.append(rest, { ..cursor, date })
                }
            }
            entry = { date: cursor.date, event_id: cursor.event.id, title: cursor.event.title }
            collect(next_cursors, through, remaining - 1, List.append(entries, entry))
        }
    }
}

mixed : List(Journal.Edit)
mixed = [
    Journal.Edit.Add({
        id: "monthly", title: "Renew", schedule: Journal.Schedule.Repeating({
            start: { year: 2026, month: 1, day: 9 },
            rule: Recurrence.Rule.Monthly({ anchor: 9, month_end: Recurrence.MonthEnd.SkipMonth }),
        }),
    }),
    Journal.Edit.Add({
        id: "one", title: "Appointment",
        schedule: Journal.Schedule.OneOff({ year: 2026, month: 1, day: 9 }),
    }),
    Journal.Edit.Add({
        id: "weekly", title: "Weekly", schedule: Journal.Schedule.Repeating({
            start: { year: 2026, month: 1, day: 9 }, rule: Recurrence.Rule.Weekly([Recurrence.Weekday.Friday]),
        }),
    }),
    Journal.Edit.Add({
        id: "later", title: "Starts Saturday", schedule: Journal.Schedule.Repeating({
            start: { year: 2026, month: 1, day: 10 }, rule: Recurrence.Rule.Weekly([Recurrence.Weekday.Friday]),
        }),
    }),
    Journal.Edit.Add({
        id: "excluded", title: "On lower bound",
        schedule: Journal.Schedule.OneOff({ year: 2026, month: 1, day: 1 }),
    }),
]

jan_start : Recurrence.Date
jan_start = { year: 2026, month: 1, day: 1 }

jan_end : Recurrence.Date
jan_end = { year: 2026, month: 1, day: 16 }

expect match Journal.replay(mixed) {
    Err(_) => Bool.False
    Ok(state) => match Agenda.between(state, jan_start, jan_end, 5) {
        Err(_) => Bool.False
        Ok(page) =>
            !page.truncated and state.sequence == 5 and
            List.map(page.entries, |entry| { day: entry.date.day, id: entry.event_id, title: entry.title }) ==
                [
                    { day: 9, id: "monthly", title: "Renew" },
                    { day: 9, id: "one", title: "Appointment" },
                    { day: 9, id: "weekly", title: "Weekly" },
                    { day: 16, id: "weekly", title: "Weekly" },
                    { day: 16, id: "later", title: "Starts Saturday" },
                ]
    }
}

expect match Journal.replay(mixed) {
    Err(_) => Bool.False
    Ok(state) => match Agenda.between(state, jan_start, jan_end, 4) {
        Err(_) => Bool.False
        Ok(page) => page.truncated and List.map(page.entries, |entry| entry.event_id) == ["monthly", "one", "weekly", "weekly"]
    }
}

expect match Journal.replay(mixed) {
    Err(_) => Bool.False
    Ok(state) => match Agenda.between(state, { year: 2026, month: 1, day: 9 }, jan_end, 2) {
        Err(_) => Bool.False
        Ok(page) => !page.truncated and List.map(page.entries, |entry| entry.event_id) == ["weekly", "later"]
    }
}

expect match Agenda.between(Journal.empty, jan_start, jan_start, 1) {
    Err(_) => Bool.False
    Ok(page) => List.is_empty(page.entries) and !page.truncated
}

expect match Agenda.between(Journal.empty, jan_end, jan_start, 1) {
    Err(Agenda.Failure.ReversedWindow) => Bool.True
    _ => Bool.False
}

expect match Agenda.between(Journal.empty, jan_start, { year: 2100, month: 2, day: 29 }, 1) {
    Err(Agenda.Failure.InvalidDate) => Bool.True
    _ => Bool.False
}

expect match Agenda.between(Journal.empty, jan_start, jan_end, 0) {
    Err(Agenda.Failure.InvalidLimit) => Bool.True
    _ => Bool.False
}

expect match Agenda.between(Journal.empty, jan_start, jan_end, 367) {
    Err(Agenda.Failure.InvalidLimit) => Bool.True
    _ => Bool.False
}

## Independent calendar fixture: 25 Dec 2026, 1 Jan and 8 Jan 2027
## are Fridays. On Jan 1 the earlier journal slot wins the tie.
expect {
    after = { year: 2026, month: 12, day: 25 }
    through = { year: 2027, month: 1, day: 8 }
    edits = [
        Journal.Edit.Add({
            id: "monthly-first", title: "First of month", schedule: Journal.Schedule.Repeating({
                start: { year: 2026, month: 12, day: 1 },
                rule: Recurrence.Rule.Monthly({ anchor: 1, month_end: Recurrence.MonthEnd.SkipMonth }),
            }),
        }),
        Journal.Edit.Add({
            id: "weekly-second", title: "Every Friday", schedule: Journal.Schedule.Repeating({
                start: after, rule: Recurrence.Rule.Weekly([Recurrence.Weekday.Friday]),
            }),
        }),
    ]
    match Journal.replay(edits) {
        Err(_) => Bool.False
        Ok(state) => match (Agenda.between(state, after, through, 2), Agenda.between(state, after, through, 3)) {
            (Ok(prefix), Ok(full)) =>
                prefix.truncated and !full.truncated and
                    List.map(full.entries, |entry| (entry.date.year, entry.date.month, entry.date.day, entry.event_id)) ==
                        [(2027, 1, 1, "monthly-first"), (2027, 1, 1, "weekly-second"), (2027, 1, 8, "weekly-second")] and
                    List.map(prefix.entries, |entry| entry.event_id) == ["monthly-first", "weekly-second"]
            _ => Bool.False
        }
    }
}
