import Journal
import Recurrence

## Pure three-way reconciliation of a single event ID. Inputs are snapshots
## from a valid journal. No chosen branch, clock, or write side effect.
Merge := {}.{
    Snapshot := [Missing, Present(Journal.Event)].{}
    Conflict := [MixedIdentifiers, CompetingCreation, DeleteVsEdit, TitleConflict, ScheduleConflict, BothFieldsConflict].{}

    reconcile : Snapshot, Snapshot, Snapshot -> Try(Snapshot, Conflict)
    reconcile = |base, left, right| {
        if !same_id(base, left) or !same_id(base, right) or !same_id(left, right) {
            Err(Conflict.MixedIdentifiers)
        } else {
            match base {
                Snapshot.Missing => reconcile_creation(left, right)
                Snapshot.Present(previous) => reconcile_update(previous, left, right)
            }
        }
    }
}

same_id : Merge.Snapshot, Merge.Snapshot -> Bool
same_id = |first, second| match first {
    Merge.Snapshot.Missing => Bool.True
    Merge.Snapshot.Present(a) => match second {
        Merge.Snapshot.Missing => Bool.True
        Merge.Snapshot.Present(b) => a.id == b.id
    }
}

reconcile_creation : Merge.Snapshot, Merge.Snapshot -> Try(Merge.Snapshot, Merge.Conflict)
reconcile_creation = |left, right| match left {
    Merge.Snapshot.Missing => Ok(canonical_snapshot(right))
    Merge.Snapshot.Present(a) => match right {
        Merge.Snapshot.Missing => Ok(canonical_snapshot(left))
        Merge.Snapshot.Present(b) =>
            if event_equal(a, b) { Ok(Merge.Snapshot.Present(canonical_event(a))) }
            else { Err(Merge.Conflict.CompetingCreation) }
    }
}

reconcile_update : Journal.Event, Merge.Snapshot, Merge.Snapshot -> Try(Merge.Snapshot, Merge.Conflict)
reconcile_update = |base, left, right| match left {
    Merge.Snapshot.Missing => match right {
        Merge.Snapshot.Missing => Ok(Merge.Snapshot.Missing)
        Merge.Snapshot.Present(event) => reconcile_delete(base, event)
    }
    Merge.Snapshot.Present(a) => match right {
        Merge.Snapshot.Missing => reconcile_delete(base, a)
        Merge.Snapshot.Present(b) => reconcile_fields(base, a, b)
    }
}

reconcile_delete : Journal.Event, Journal.Event -> Try(Merge.Snapshot, Merge.Conflict)
reconcile_delete = |base, event|
    if event_equal(base, event) { Ok(Merge.Snapshot.Missing) } else { Err(Merge.Conflict.DeleteVsEdit) }

reconcile_fields : Journal.Event, Journal.Event, Journal.Event -> Try(Merge.Snapshot, Merge.Conflict)
reconcile_fields = |base, left, right| {
    title_clash = left.title != right.title and left.title != base.title and right.title != base.title
    schedule_clash = !same_schedule(left.schedule, right.schedule) and
        !same_schedule(base.schedule, left.schedule) and !same_schedule(base.schedule, right.schedule)
    if title_clash and schedule_clash {
        Err(Merge.Conflict.BothFieldsConflict)
    } else if title_clash {
        Err(Merge.Conflict.TitleConflict)
    } else if schedule_clash {
        Err(Merge.Conflict.ScheduleConflict)
    } else {
        title = if left.title == base.title { right.title } else { left.title }
        schedule = if same_schedule(base.schedule, left.schedule) { right.schedule } else { left.schedule }
        Ok(Merge.Snapshot.Present({ id: base.id, title, schedule: canonical_schedule(schedule) }))
    }
}

canonical_snapshot : Merge.Snapshot -> Merge.Snapshot
canonical_snapshot = |snapshot| match snapshot {
    Merge.Snapshot.Missing => Merge.Snapshot.Missing
    Merge.Snapshot.Present(event) => Merge.Snapshot.Present(canonical_event(event))
}

canonical_event : Journal.Event -> Journal.Event
canonical_event = |event| { ..event, schedule: canonical_schedule(event.schedule) }

canonical_schedule : Journal.Schedule -> Journal.Schedule
canonical_schedule = |schedule| match schedule {
    Journal.Schedule.OneOff(_) => schedule
    Journal.Schedule.Repeating(repeating) => match repeating.rule {
        Recurrence.Rule.Monthly(_) => schedule
        Recurrence.Rule.Weekly(days) =>
            Journal.Schedule.Repeating({ ..repeating, rule: Recurrence.Rule.Weekly(canonical_days(days)) })
    }
}

ordered_week : List(Recurrence.Weekday)
ordered_week = [
    Recurrence.Weekday.Monday, Recurrence.Weekday.Tuesday, Recurrence.Weekday.Wednesday, Recurrence.Weekday.Thursday,
    Recurrence.Weekday.Friday, Recurrence.Weekday.Saturday, Recurrence.Weekday.Sunday,
]

canonical_days : List(Recurrence.Weekday) -> List(Recurrence.Weekday)
canonical_days = |days| List.keep_if(ordered_week, |candidate|
    List.any(days, |day| weekday_index(day) == weekday_index(candidate)))

weekday_index : Recurrence.Weekday -> U64
weekday_index = |day| match day {
    Recurrence.Weekday.Monday => 1
    Recurrence.Weekday.Tuesday => 2
    Recurrence.Weekday.Wednesday => 3
    Recurrence.Weekday.Thursday => 4
    Recurrence.Weekday.Friday => 5
    Recurrence.Weekday.Saturday => 6
    Recurrence.Weekday.Sunday => 7
}

event_equal : Journal.Event, Journal.Event -> Bool
event_equal = |first, second|
    first.id == second.id and first.title == second.title and same_schedule(first.schedule, second.schedule)

same_date : Recurrence.Date, Recurrence.Date -> Bool
same_date = |a, b| a.year == b.year and a.month == b.month and a.day == b.day

same_schedule : Journal.Schedule, Journal.Schedule -> Bool
same_schedule = |first, second| match first {
    Journal.Schedule.OneOff(date) => match second {
        Journal.Schedule.OneOff(other_date) => same_date(date, other_date)
        Journal.Schedule.Repeating(_) => Bool.False
    }
    Journal.Schedule.Repeating(a) => match second {
        Journal.Schedule.OneOff(_) => Bool.False
        Journal.Schedule.Repeating(b) => same_date(a.start, b.start) and same_rule(a.rule, b.rule)
    }
}

same_rule : Recurrence.Rule, Recurrence.Rule -> Bool
same_rule = |first, second| match first {
    Recurrence.Rule.Weekly(a) => match second {
        Recurrence.Rule.Weekly(b) => List.map(canonical_days(a), weekday_index) == List.map(canonical_days(b), weekday_index)
        Recurrence.Rule.Monthly(_) => Bool.False
    }
    Recurrence.Rule.Monthly(a) => match second {
        Recurrence.Rule.Weekly(_) => Bool.False
        Recurrence.Rule.Monthly(b) => a.anchor == b.anchor and month_policy(a.month_end) == month_policy(b.month_end)
    }
}

month_policy : Recurrence.MonthEnd -> U64
month_policy = |policy| match policy {
    Recurrence.MonthEnd.SkipMonth => 1
    Recurrence.MonthEnd.LastDay => 2
}

origin : Journal.Event
origin = { id: "event", title: "Original", schedule: Journal.Schedule.OneOff({ year: 2026, month: 1, day: 3 }) }

retitled : Journal.Event
retitled = { ..origin, title: "New" }

moved : Journal.Event
moved = { ..origin, schedule: Journal.Schedule.OneOff({ year: 2026, month: 1, day: 4 }) }

weekly_a : Journal.Event
weekly_a = {
    ..origin, schedule: Journal.Schedule.Repeating({
        start: { year: 2026, month: 1, day: 3 },
        rule: Recurrence.Rule.Weekly([Recurrence.Weekday.Friday, Recurrence.Weekday.Monday, Recurrence.Weekday.Friday]),
    }),
}

weekly_b : Journal.Event
weekly_b = {
    ..origin, schedule: Journal.Schedule.Repeating({
        start: { year: 2026, month: 1, day: 3 },
        rule: Recurrence.Rule.Weekly([Recurrence.Weekday.Monday, Recurrence.Weekday.Friday]),
    }),
}

matches : Try(Merge.Snapshot, Merge.Conflict), Journal.Event -> Bool
matches = |outcome, expected| match outcome {
    Ok(Merge.Snapshot.Present(event)) => event_equal(event, expected)
    _ => Bool.False
}

canonical_week : Try(Merge.Snapshot, Merge.Conflict) -> Bool
canonical_week = |outcome| match outcome {
    Ok(Merge.Snapshot.Present(event)) => match event.schedule {
        Journal.Schedule.Repeating(repeating) => match repeating.rule {
            Recurrence.Rule.Weekly(days) => List.map(days, weekday_index) == [1, 5] and event_equal(event, weekly_b)
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect {
    base = Merge.Snapshot.Present(origin)
    a = Merge.Snapshot.Present(retitled)
    b = Merge.Snapshot.Present(moved)
    expected = { ..moved, title: "New" }
    matches(Merge.reconcile(base, a, b), expected) and matches(Merge.reconcile(base, b, a), expected)
}

expect {
    base = Merge.Snapshot.Missing
    a = Merge.Snapshot.Present(weekly_a)
    b = Merge.Snapshot.Present(weekly_b)
    canonical_week(Merge.reconcile(base, a, b)) and canonical_week(Merge.reconcile(base, b, a)) and
    canonical_week(Merge.reconcile(Merge.Snapshot.Present(origin), a, b)) and
    canonical_week(Merge.reconcile(Merge.Snapshot.Present(origin), b, a))
}

expect {
    base = Merge.Snapshot.Present(origin)
    same = Merge.Snapshot.Present(origin)
    updated = Merge.Snapshot.Present(retitled)
    matches(Merge.reconcile(base, same, updated), retitled) and matches(Merge.reconcile(base, updated, same), retitled) and
    matches(Merge.reconcile(base, updated, updated), retitled)
}

expect canonical_week(Merge.reconcile(Merge.Snapshot.Missing, Merge.Snapshot.Present(weekly_a), Merge.Snapshot.Missing))
expect canonical_week(Merge.reconcile(Merge.Snapshot.Missing, Merge.Snapshot.Missing, Merge.Snapshot.Present(weekly_a)))

is_deleted : Try(Merge.Snapshot, Merge.Conflict) -> Bool
is_deleted = |result| match result {
    Ok(Merge.Snapshot.Missing) => Bool.True
    _ => Bool.False
}

expect {
    base = Merge.Snapshot.Present(weekly_a)
    deletion = Merge.Snapshot.Missing
    equivalent = Merge.Snapshot.Present(weekly_b)
    is_deleted(Merge.reconcile(base, deletion, deletion)) and
    is_deleted(Merge.reconcile(base, deletion, equivalent)) and is_deleted(Merge.reconcile(base, equivalent, deletion))
}

conflict_kind : Try(Merge.Snapshot, Merge.Conflict) -> U64
conflict_kind = |result| match result {
    Ok(_) => 0
    Err(problem) => match problem {
        Merge.Conflict.MixedIdentifiers => 1
        Merge.Conflict.CompetingCreation => 2
        Merge.Conflict.DeleteVsEdit => 3
        Merge.Conflict.TitleConflict => 4
        Merge.Conflict.ScheduleConflict => 5
        Merge.Conflict.BothFieldsConflict => 6
    }
}

pair_conflict : Merge.Snapshot, Merge.Snapshot, Merge.Snapshot, U64 -> Bool
pair_conflict = |base, left, right, expected|
    conflict_kind(Merge.reconcile(base, left, right)) == expected and conflict_kind(Merge.reconcile(base, right, left)) == expected

expect pair_conflict(Merge.Snapshot.Missing, Merge.Snapshot.Present(origin), Merge.Snapshot.Present({ ..origin, id: "wrong" }), 1)
expect pair_conflict(Merge.Snapshot.Missing, Merge.Snapshot.Present(origin), Merge.Snapshot.Present(retitled), 2)
expect pair_conflict(Merge.Snapshot.Present(origin), Merge.Snapshot.Missing, Merge.Snapshot.Present(retitled), 3)
expect pair_conflict(Merge.Snapshot.Present(origin), Merge.Snapshot.Present(retitled), Merge.Snapshot.Present({ ..origin, title: "Different" }), 4)
expect pair_conflict(Merge.Snapshot.Present(origin), Merge.Snapshot.Present(moved), Merge.Snapshot.Present(weekly_a), 5)
expect pair_conflict(
    Merge.Snapshot.Present(origin), Merge.Snapshot.Present({ ..moved, title: "Moved" }),
    Merge.Snapshot.Present({ ..weekly_a, title: "Weekly" }), 6,
)
