import cal.Recurrence
import cal.Weekly

WeeklyConsumer := {}.{}

d : U64, U64 -> Recurrence.Date
d = |month, day| { year: 2026, month, day }

k : Recurrence.Date -> U64
k = |date| date.year * 10000 + date.month * 100 + date.day

rule : Weekly.Rule
rule = { start: d(1, 2), interval: 2,
    weekdays: [Recurrence.Weekday.Friday, Recurrence.Weekday.Monday, Recurrence.Weekday.Friday],
    ending: Weekly.Ending.Unlimited, excluded: [] }

same : Try(Weekly.Preview, Weekly.Failure), List(U64), Bool -> Bool
same = |v, wanted, truncated| match v {
    Ok(out) => List.map(out.dates, k) == wanted and out.truncated == truncated
    Err(_) => Bool.False
}

## Jan 1, 2026 is Thursday. Walk every calendar day in Jan and Feb
## independently, with the week of Dec 29 counted as week zero.
oracle : U64, U64 -> List(U64)
oracle = |every, count| {
    dates = List.map_with_index(List.repeat(0.U8, 59), |_, i| {
        date = if i < 31 { d(1, i + 1) } else { d(2, i - 30) }
        { date, elapsed: i + 3 }
    })
    eligible = List.keep_if(dates, |row| row.elapsed >= 4 and
        (row.elapsed / 7) % every == 0 and (row.elapsed % 7 == 0 or row.elapsed % 7 == 4))
    List.map(List.keep_if(List.take_first(eligible, count), |row| k(row.date) >= 20260110 and
        k(row.date) != 20260112), |row| k(row.date))
}

expect List.all([1.U64, 2, 3, 5], |every| List.all([1.U64, 4, 7, 32], |n| {
    spec = { ..rule, interval: every, ending: Weekly.Ending.Count(n), excluded: [d(1, 12)] }
    same(Weekly.preview(spec, d(1, 10), d(2, 28), 30), oracle(every, n), Bool.False)
}))

expect {
    spec = { ..rule, ending: Weekly.Ending.Until(d(1, 26)), excluded: [d(1, 12)] }
    same(Weekly.preview(spec, d(1, 10), d(2, 28), 1), [20260116], Bool.True) and
        same(Weekly.preview(spec, d(1, 10), d(2, 28), 2), [20260116, 20260126], Bool.False)
}

expect same(Weekly.preview(rule, d(2, 8), d(2, 13), 2), [20260209, 20260213], Bool.False)

expect {
    start : Recurrence.Date
    start = { year: 2024, month: 2, day: 26 }
    through : Recurrence.Date
    through = { year: 2024, month: 3, day: 14 }
    spec = { ..rule, start, weekdays: [Recurrence.Weekday.Monday, Recurrence.Weekday.Thursday] }
    same(Weekly.preview(spec, start, through, 4), [20240226, 20240229, 20240311, 20240314], Bool.False)
}

expect match Weekly.preview({ ..rule, start: d(1, 1) }, d(1, 1), d(2, 1), 3) {
    Err(Weekly.Failure.StartNotSelected) => Bool.True
    _ => Bool.False
}

## The local table starts Monday Dec 25, 2023. Derive membership by
## walking one civil day at a time, with Jan 1 at fixed offset 7.
year_turn_day : U64 -> Recurrence.Date
year_turn_day = |offset| if offset < 7 {
    { year: 2023, month: 12, day: 25 + offset }
} else {
    { year: 2024, month: 1, day: offset - 6 }
}

year_turn_rule : U64, Weekly.Ending -> Weekly.Rule
year_turn_rule = |interval, ending| {
    start: year_turn_day(4), interval, ending,
    weekdays: [Recurrence.Weekday.Friday, Recurrence.Weekday.Monday, Recurrence.Weekday.Friday],
    excluded: [year_turn_day(11), year_turn_day(21)],
}

year_turn_model : U64, U64, U64, U64 -> List(U64)
year_turn_model = |interval, count, from, until| {
    days = List.map_with_index(List.repeat(0.U8, 38), |_, i| i)
    eligible = List.keep_if(days, |day|
        day >= 4 and day <= until and (day / 7) % interval == 0 and
            (day % 7 == 0 or day % 7 == 4))
    visible = List.keep_if(List.take_first(eligible, count), |day| day >= from and day != 11 and day != 21)
    List.map(visible, |day| k(year_turn_day(day)))
}

turn_count_case : U64, U64, U64, U64 -> Bool
turn_count_case = |interval, count, from, limit| {
    all_visible = year_turn_model(interval, count, from, 37)
    proposal = Weekly.preview(year_turn_rule(interval, Weekly.Ending.Count(count)), year_turn_day(from), year_turn_day(37), limit)
    same(proposal, List.take_first(all_visible, limit), List.len(all_visible) > limit)
}

turn_until_case : U64, U64, U64 -> Bool
turn_until_case = |interval, from, until| {
    all_visible = year_turn_model(interval, 38, from, until)
    proposal = Weekly.preview(year_turn_rule(interval, Weekly.Ending.Until(year_turn_day(until))), year_turn_day(from), year_turn_day(37), 20)
    same(proposal, all_visible, Bool.False)
}

expect List.all([1.U64, 2, 3, 4], |interval| List.all([1.U64, 3, 4, 8, 20], |count|
    List.all([6.U64, 13, 20, 27], |from| turn_count_case(interval, count, from, 20))))

expect List.all([1.U64, 2, 3], |interval| List.all([1.U64, 2, 3], |limit|
    List.all([6.U64, 20], |from| turn_count_case(interval, 20, from, limit))))

expect List.all([1.U64, 2, 3], |interval| List.all([6.U64, 13, 20], |from|
    List.all([7.U64, 14, 21, 28, 37], |until| turn_until_case(interval, from, until))))

expect same(
    Weekly.preview(year_turn_rule(2, Weekly.Ending.Until(year_turn_day(14))), year_turn_day(6), year_turn_day(37), 20),
    [20240108], Bool.False,
)

expect {
    rule = {
        start: { year: 2024, month: 1, day: 1 },
        interval: 1,
        weekdays: [Recurrence.Weekday.Monday, Recurrence.Weekday.Wednesday],
        ending: Weekly.Ending.Count(4),
        excluded: [{ year: 2024, month: 1, day: 3 }],
    }
    on_mon = match Weekly.occurs_on(rule, { year: 2024, month: 1, day: 1 }) {
        Ok(hit) => hit
        Err(_) => Bool.False
    }
    excluded_wed = match Weekly.occurs_on(rule, { year: 2024, month: 1, day: 3 }) {
        Ok(hit) => !hit
        Err(_) => Bool.False
    }
    next_after_tue = match Weekly.next_on_or_after(rule, { year: 2024, month: 1, day: 2 }, { year: 2024, month: 1, day: 31 }) {
        Ok(Weekly.Next.On(d)) => d.year == 2024 and d.month == 1 and d.day == 8
        _ => Bool.False
    }
    past_count = match Weekly.next_on_or_after(rule, { year: 2024, month: 1, day: 15 }, { year: 2024, month: 1, day: 31 }) {
        Ok(Weekly.Next.None) => Bool.True
        _ => Bool.False
    }
    on_mon and excluded_wed and next_after_tue and past_count
}
