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
