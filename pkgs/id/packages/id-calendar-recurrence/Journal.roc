import Recurrence

## Pure calendar journal. The caller supplies stable event IDs and civil
## dates. State produced by apply/replay is in accepted insertion order;
## replacing an event retains its slot and deleting it removes that slot.
Journal := {}.{
    Schedule := [OneOff(Recurrence.Date), Repeating({ start : Recurrence.Date, rule : Recurrence.Rule })].{}
    Event := { id : Str, title : Str, schedule : Schedule }.{}
    Edit := [Add(Event), Replace(Event), Delete(Str)].{}
    State := { events : List(Event), sequence : U64 }.{}
    Failure := [InvalidId, BlankTitle, InvalidDate, InvalidRule, AlreadyExists, MissingEvent].{}
    ReplayFailure := { ordinal : U64, reason : Failure }.{}

    empty : State
    empty = { events: [], sequence: 0 }

    apply : State, Edit -> Try(State, Failure)
    apply = |state, edit| {
        match edit {
            Edit.Add(event) => match validate_event(event) {
                Err(problem) => Err(problem)
                Ok(_) =>
                    if has_id(state.events, event.id) {
                        Err(Failure.AlreadyExists)
                    } else {
                        Ok(advance(state, List.append(state.events, event)))
                    }
            }
            Edit.Replace(event) => match validate_event(event) {
                Err(problem) => Err(problem)
                Ok(_) =>
                    if has_id(state.events, event.id) {
                        Ok(advance(state, List.map(state.events, |existing|
                            if existing.id == event.id { event } else { existing })))
                    } else {
                        Err(Failure.MissingEvent)
                    }
            }
            Edit.Delete(id) =>
                if !valid_id(id) {
                    Err(Failure.InvalidId)
                } else if has_id(state.events, id) {
                    Ok(advance(state, List.keep_if(state.events, |existing| existing.id != id)))
                } else {
                    Err(Failure.MissingEvent)
                }
        }
    }

    ## Rebuilds from sequence zero, returning the first refusal at its
    ## one-based edit position rather than skipping it or applying the tail.
    replay : List(Edit) -> Try(State, ReplayFailure)
    replay = |edits| replay_from(edits, 0, empty)
}

valid_id : Str -> Bool
valid_id = |id| id != "" and Str.trim(id) == id

has_id : List(Journal.Event), Str -> Bool
has_id = |events, id| List.any(events, |event| event.id == id)

advance : Journal.State, List(Journal.Event) -> Journal.State
advance = |state, events| { events, sequence: state.sequence + 1 }

validate_event : Journal.Event -> Try({}, Journal.Failure)
validate_event = |event| {
    if !valid_id(event.id) {
        Err(Journal.Failure.InvalidId)
    } else if Str.trim(event.title) == "" {
        Err(Journal.Failure.BlankTitle)
    } else {
        match event.schedule {
            Journal.Schedule.OneOff(date) =>
                if Recurrence.is_valid_date(date) { Ok({}) } else { Err(Journal.Failure.InvalidDate) }
            Journal.Schedule.Repeating(repeating) =>
                # An equal-endpoint preview still validates both date and rule,
                # without treating year-9999 exhaustion as an invalid rule.
                match Recurrence.preview(repeating.start, repeating.start, repeating.rule, 1) {
                    Ok(_) => Ok({})
                    Err(Recurrence.PreviewFailure.InvalidDate) => Err(Journal.Failure.InvalidDate)
                    Err(_) => Err(Journal.Failure.InvalidRule)
                }
        }
    }
}

replay_from : List(Journal.Edit), U64, Journal.State -> Try(Journal.State, Journal.ReplayFailure)
replay_from = |edits, index, state| match List.get(edits, index) {
    Err(_) => Ok(state)
    Ok(edit) => match Journal.apply(state, edit) {
        Err(reason) => Err({ ordinal: index + 1, reason })
        Ok(next) => replay_from(edits, index + 1, next)
    }
}

once : Journal.Event
once = {
    id: "one",
    title: "Review",
    schedule: Journal.Schedule.OneOff({ year: 2026, month: 12, day: 4 }),
}

weekly : Journal.Event
weekly = {
    id: "weekly",
    title: "Weekly review",
    schedule: Journal.Schedule.Repeating({
        start: { year: 2026, month: 12, day: 4 },
        rule: Recurrence.Rule.Weekly([Recurrence.Weekday.Friday]),
    }),
}

updated : Journal.Event
updated = {
    ..once,
    title: "Monthly review",
    schedule: Journal.Schedule.Repeating({
        start: { year: 9999, month: 12, day: 31 },
        rule: Recurrence.Rule.Monthly({ anchor: 31, month_end: Recurrence.MonthEnd.LastDay }),
    }),
}

expect match Journal.replay([Journal.Edit.Add(once), Journal.Edit.Add(weekly), Journal.Edit.Replace(updated)]) {
    Err(_) => Bool.False
    Ok(state) => match List.first(state.events) {
        Err(_) => Bool.False
        Ok(first) => {
            schedule_preserved = match first.schedule {
                Journal.Schedule.Repeating(repeating) => match repeating.rule {
                    Recurrence.Rule.Monthly(monthly) => match monthly.month_end {
                        Recurrence.MonthEnd.LastDay =>
                            repeating.start.year == 9999 and repeating.start.month == 12 and repeating.start.day == 31 and monthly.anchor == 31
                        _ => Bool.False
                    }
                    _ => Bool.False
                }
                _ => Bool.False
            }
            state.sequence == 3 and List.map(state.events, |event| event.id) == ["one", "weekly"] and
            first.title == "Monthly review" and schedule_preserved
        }
    }
}

expect match Journal.replay([Journal.Edit.Add(once), Journal.Edit.Add(weekly), Journal.Edit.Delete("one"), Journal.Edit.Add(once)]) {
    Err(_) => Bool.False
    Ok(state) => state.sequence == 4 and List.map(state.events, |event| event.id) == ["weekly", "one"]
}

expect match Journal.replay([Journal.Edit.Add(once), Journal.Edit.Add(once), Journal.Edit.Delete("missing")]) {
    Ok(_) => Bool.False
    Err(failure) => match failure.reason {
        Journal.Failure.AlreadyExists => failure.ordinal == 2
        _ => Bool.False
    }
}

expect match Journal.apply(Journal.empty, Journal.Edit.Replace(once)) {
    Err(Journal.Failure.MissingEvent) => Bool.True
    _ => Bool.False
}

expect match Journal.apply(Journal.empty, Journal.Edit.Delete("missing")) {
    Err(Journal.Failure.MissingEvent) => Bool.True
    _ => Bool.False
}

expect match Journal.apply(Journal.empty, Journal.Edit.Add({ ..once, id: " " })) {
    Err(Journal.Failure.InvalidId) => Bool.True
    _ => Bool.False
}

expect match Journal.apply(Journal.empty, Journal.Edit.Add({ ..once, title: " \t " })) {
    Err(Journal.Failure.BlankTitle) => Bool.True
    _ => Bool.False
}

expect match Journal.apply(Journal.empty, Journal.Edit.Add({
    ..once, schedule: Journal.Schedule.OneOff({ year: 2100, month: 2, day: 29 }),
})) {
    Err(Journal.Failure.InvalidDate) => Bool.True
    _ => Bool.False
}

expect match Journal.apply(Journal.empty, Journal.Edit.Add({
    ..weekly, schedule: Journal.Schedule.Repeating({
        start: { year: 2026, month: 12, day: 4 }, rule: Recurrence.Rule.Weekly([]),
    }),
})) {
    Err(Journal.Failure.InvalidRule) => Bool.True
    _ => Bool.False
}


expect {
    add_once = Journal.Edit.Add(once)
    add_weekly = Journal.Edit.Add(weekly)
    replace_once = Journal.Edit.Replace(updated)
    delete_weekly = Journal.Edit.Delete("weekly")
    match Journal.apply(Journal.empty, add_once) {
        Err(_) => Bool.False
        Ok(first) => match Journal.apply(first, add_weekly) {
            Err(_) => Bool.False
            Ok(second) => match Journal.apply(second, replace_once) {
                Err(_) => Bool.False
                Ok(third) => match Journal.apply(third, delete_weekly) {
                    Err(_) => Bool.False
                    Ok(direct) => match Journal.replay([add_once, add_weekly, replace_once, delete_weekly]) {
                        Err(_) => Bool.False
                        Ok(replayed) =>
                            direct.sequence == 4 and replayed.sequence == direct.sequence and
                            retained_monthly_event(direct.events) and retained_monthly_event(replayed.events)
                    }
                }
            }
        }
    }
}

retained_monthly_event : List(Journal.Event) -> Bool
retained_monthly_event = |events| {
    if List.len(events) != 1 {
        Bool.False
    } else {
        match List.first(events) {
            Err(_) => Bool.False
            Ok(event) => match event.schedule {
                Journal.Schedule.OneOff(_) => Bool.False
                Journal.Schedule.Repeating(repeating) => match repeating.rule {
                    Recurrence.Rule.Weekly(_) => Bool.False
                    Recurrence.Rule.Monthly(monthly) => match monthly.month_end {
                        Recurrence.MonthEnd.SkipMonth => Bool.False
                        Recurrence.MonthEnd.LastDay =>
                            event.id == "one" and event.title == "Monthly review" and
                            repeating.start.year == 9999 and repeating.start.month == 12 and
                            repeating.start.day == 31 and monthly.anchor == 31
                    }
                }
            }
        }
    }
}
